use crate::{
    common::script::typing_text,
    config::{Config, Mode},
    constants::{
        MAX_CUSTOM_LINE_COUNT, MAX_CUSTOM_TIME, MAX_CUSTOM_WORD_COUNT, MIN_CUSTOM_LINE_COUNT,
        MIN_CUSTOM_TIME, MIN_CUSTOM_WORD_COUNT,
    },
};

#[derive(Debug, Clone, PartialEq)]
pub struct Modal {
    pub ctx: ModalContext,
    pub kind: ModalKind,
    pub title: String,
    pub description: String,
    pub buffer: Option<InputBuffer>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ModalKind {
    Input,
    Confirmation,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ModalContext {
    CustomTime,
    CustomWordCount,
    CustomLineCount,
    OwnWords,
    BannerName,
    DeleteReplays,
    Reset,
    ExitConfirmation,
}

/// Typing always goes on at the end
#[derive(Debug, Clone, PartialEq)]
pub struct InputBuffer {
    pub input: String,
    /// What counts as long as nothing is typed
    pub placeholder: String,
    pub is_numeric: bool,
    pub error: Option<String>,
    /// Limits of the number or of the word count for a passage
    pub min_val: u16,
    pub max_val: u16,
    /// Update at word boundaries so pasting a long passage takes linear time.
    word_count: usize,
}

impl InputBuffer {
    fn number(min: usize, max: usize) -> Self {
        Self {
            input: String::new(),
            placeholder: String::new(),
            is_numeric: true,
            error: None,
            min_val: min as u16,
            max_val: max as u16,
            word_count: 0,
        }
    }

    fn at_word_boundary(&self) -> bool {
        self.input.is_empty() || self.input.ends_with(char::is_whitespace)
    }
}

impl Modal {
    pub fn new(ctx: ModalContext) -> Self {
        let (title, description, buffer) = match ctx {
            ModalContext::CustomTime => (
                "Custom Time",
                "Enter desired test duration (seconds)",
                Some(InputBuffer::number(MIN_CUSTOM_TIME, MAX_CUSTOM_TIME)),
            ),
            ModalContext::CustomWordCount => (
                "Custom Word Count",
                "Enter desired word count",
                Some(InputBuffer::number(
                    MIN_CUSTOM_WORD_COUNT,
                    MAX_CUSTOM_WORD_COUNT,
                )),
            ),
            ModalContext::CustomLineCount => (
                "Custom Line Count",
                "How many visible lines?",
                Some(InputBuffer::number(
                    MIN_CUSTOM_LINE_COUNT,
                    MAX_CUSTOM_LINE_COUNT,
                )),
            ),
            ModalContext::BannerName => (
                "Banner Name",
                "Up to 24 columns. Leave blank for typist.",
                Some(InputBuffer {
                    is_numeric: false,
                    ..InputBuffer::number(0, 24)
                }),
            ),
            ModalContext::OwnWords => (
                "Your Own Words",
                "Type or paste the text of the test",
                Some(InputBuffer {
                    is_numeric: false,
                    ..InputBuffer::number(MIN_CUSTOM_WORD_COUNT, MAX_CUSTOM_WORD_COUNT)
                }),
            ),
            ModalContext::DeleteReplays => (
                "Delete Replays",
                "Delete all replays? The results stay",
                None,
            ),
            ModalContext::Reset => (
                "Reset Everything",
                "Delete all results, badges, replays and settings?",
                None,
            ),
            ModalContext::ExitConfirmation => {
                ("Exit Termitype", "Are you sure you want to exit?", None)
            }
        };
        let kind = match buffer {
            Some(_) => ModalKind::Input,
            None => ModalKind::Confirmation,
        };
        Modal {
            ctx,
            kind,
            title: title.to_string(),
            description: description.to_string(),
            buffer,
        }
    }

    /// Shows what the setting is now
    pub fn with_current(ctx: ModalContext, config: &Config) -> Self {
        let mut modal = Self::new(ctx);
        let Some(buffer) = &mut modal.buffer else {
            return modal;
        };
        match (&modal.ctx, config.current_mode()) {
            (ModalContext::CustomTime, Mode::Time(value))
            | (ModalContext::CustomWordCount, Mode::Words(value)) => {
                buffer.placeholder = value.to_string();
            }
            (ModalContext::CustomLineCount, _) => {
                buffer.placeholder = config.current_line_count().to_string();
            }
            (ModalContext::BannerName, _) => {
                buffer.placeholder = "typist".into();
                buffer.input = config.chosen_banner_name().into();
                buffer.word_count = buffer.input.split_whitespace().count();
            }
            // nobody wants to type all of it again because of one word
            (ModalContext::OwnWords, _) => {
                buffer.input = config.own_words().unwrap_or_default().to_string();
                buffer.word_count = buffer.input.split_whitespace().count();
            }
            _ => {}
        }
        modal
    }

    pub fn handle_input(&mut self, c: char) {
        let Some(buf) = self.buffer.as_mut() else {
            return;
        };
        // a text that is pasted has line breaks
        let c = if c.is_whitespace() { ' ' } else { c };
        if c.is_control() || (buf.is_numeric && !c.is_ascii_digit()) {
            return;
        }
        let starts_word = !buf.is_numeric && buf.at_word_boundary();
        if c.is_ascii() {
            if c != ' ' || !buf.input.is_empty() {
                buf.input.push(c);
            }
        } else {
            // Only the last character can combine with what was just typed.
            // Normalize the editable text too, so the preview and test agree.
            let start = buf.input.char_indices().next_back().map_or(0, |(i, _)| i);
            buf.input.push(c);
            if let std::borrow::Cow::Owned(tail) = typing_text(&buf.input[start..]) {
                buf.input.replace_range(start.., &tail);
            }
        }
        if starts_word && !buf.at_word_boundary() {
            buf.word_count += 1;
        }
        // Keep even an invalid paste intact so it can be corrected.
        buf.error = Self::find_problem(&self.ctx, buf);
    }

    pub fn handle_backspace(&mut self) {
        if let Some(buf) = self.buffer.as_mut()
            && let Some(c) = buf.input.pop()
        {
            if !buf.is_numeric && !c.is_whitespace() && buf.at_word_boundary() {
                buf.word_count -= 1;
            }
            buf.error = Self::find_problem(&self.ctx, buf);
        }
    }

    /// Confirm only the exact value displayed in the field.
    pub fn get_value(&self) -> Result<String, &str> {
        // TODO: add custom error
        match &self.buffer {
            Some(buf) if Self::find_problem(&self.ctx, buf).is_some() => Err("Invalid Input"),
            Some(buf) => Ok(buf.input.clone()),
            None => Err("No buffer present, he went for milk...a while ago"),
        }
    }

    /// Whether something has to be entered first. An empty field where nobody typed is fine, and changes
    /// nothing
    pub fn is_unfinished(&self) -> bool {
        self.buffer.as_ref().is_some_and(|buf| buf.error.is_some())
    }

    pub fn is_confirmation_modal(&self) -> bool {
        matches!(self.kind, ModalKind::Confirmation)
    }

    fn find_problem(ctx: &ModalContext, buf: &InputBuffer) -> Option<String> {
        if *ctx == ModalContext::BannerName {
            return crate::badges::banner_name(&buf.input).err();
        }
        if buf.input.is_empty() || (!buf.is_numeric && buf.word_count == 0) {
            return Some("Input field cannot be empty".to_string());
        }
        if !buf.is_numeric {
            return (buf.word_count > usize::from(buf.max_val))
                .then(|| format!("At most {} words", buf.max_val));
        }
        match buf.input.parse::<u64>() {
            Ok(val) if val < u64::from(buf.min_val) => {
                Some(format!("Value must be at least {}", buf.min_val))
            }
            Ok(val) if val > u64::from(buf.max_val) => {
                Some(format!("Value must not exceed {}", buf.max_val))
            }
            Ok(_) => None,
            Err(_) => Some("Invalid number format".to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_modal_creation() {
        let modal = Modal::new(ModalContext::CustomTime);
        assert_eq!(modal.title, "Custom Time");
        assert_eq!(modal.description, "Enter desired test duration (seconds)");
        assert_eq!(modal.kind, ModalKind::Input);
        assert!(modal.buffer.is_some());
        assert!(modal.buffer.as_ref().unwrap().input.is_empty());
        assert!(modal.buffer.as_ref().unwrap().error.is_none());
        assert_eq!(
            modal.buffer.as_ref().unwrap().min_val,
            MIN_CUSTOM_TIME as u16
        );
        assert_eq!(modal.buffer.unwrap().max_val, MAX_CUSTOM_TIME as u16);

        let confirmation_modal = Modal::new(ModalContext::ExitConfirmation);
        assert_eq!(confirmation_modal.kind, ModalKind::Confirmation);
        assert!(confirmation_modal.buffer.is_none());
    }

    #[test]
    fn test_modal_valid_input() {
        let mut modal = Modal::new(ModalContext::CustomTime);
        modal.handle_input('6');
        modal.handle_input('0');

        assert_eq!(modal.get_value(), Ok("60".to_string()));
        assert!(modal.buffer.is_some());
        assert!(modal.buffer.unwrap().error.is_none());
    }

    #[test]
    fn test_modal_invalid_input() {
        let mut modal = Modal::new(ModalContext::CustomTime);
        modal.handle_input('0');
        assert!(modal.buffer.as_ref().unwrap().error.is_some());

        assert_eq!(modal.get_value(), Err("Invalid Input"));
    }

    #[test]
    fn test_modal_backsapce() {
        let mut modal = Modal::new(ModalContext::CustomTime);
        modal.handle_input('1');
        modal.handle_input('2');
        modal.handle_input('3');
        assert_eq!(modal.get_value(), Ok("123".to_string()));

        modal.handle_backspace();
        assert_eq!(modal.get_value(), Ok("12".to_string()));

        modal.handle_backspace();
        assert_eq!(modal.get_value(), Ok("1".to_string()));

        modal.handle_backspace();
        assert!(modal.buffer.as_ref().unwrap().input.is_empty());
    }

    #[test]
    fn test_modal_backspace_edge() {
        let mut modal = Modal::new(ModalContext::CustomWordCount);
        let numbers = "5000";
        assert_eq!(numbers, MAX_CUSTOM_WORD_COUNT.to_string());
        for c in numbers.chars() {
            modal.handle_input(c);
        }
        modal.handle_input('1');
        assert!(modal.is_unfinished());
        assert_eq!(modal.buffer.as_ref().unwrap().input, "50001");
        modal.handle_backspace();
        assert_eq!(modal.get_value(), Ok("5000".to_string()));
        modal.handle_backspace();
        assert_eq!(modal.get_value(), Ok("500".to_string()));
        modal.handle_backspace();
        assert_eq!(modal.get_value(), Ok("50".to_string()));
    }

    #[test]
    fn test_input_error_and_then_correct_input() {
        let mut modal = Modal::new(ModalContext::CustomLineCount);
        modal.handle_input('1');
        modal.handle_input('2');
        assert!(modal.is_unfinished());
        modal.handle_backspace();
        modal.handle_input('0');
        assert_eq!(modal.get_value(), Ok("10".to_string()));
    }

    #[test]
    fn test_modal_above_max_value() {
        let mut modal = Modal::new(ModalContext::CustomTime);
        modal.handle_input('6');
        modal.handle_input('0');
        modal.handle_input('0');
        assert_eq!(
            modal.buffer.as_ref().unwrap().error,
            Some("Value must not exceed 300".to_string())
        );
        assert_eq!(modal.buffer.as_ref().unwrap().input, "600");
        assert!(modal.get_value().is_err());
        assert!(modal.is_unfinished());
        modal.handle_backspace();
        assert_eq!(modal.get_value(), Ok("60".to_string()));
        assert!(!modal.is_unfinished());
    }

    #[test]
    fn test_modal_empty_after_backspace() {
        let mut modal = Modal::new(ModalContext::CustomTime);
        modal.handle_input('1');
        assert_eq!(modal.get_value(), Ok("1".to_string()));
        modal.handle_backspace();
        assert_eq!(
            modal.buffer.as_ref().unwrap().error,
            Some("Input field cannot be empty".to_string())
        );
        assert_eq!(modal.get_value(), Err("Invalid Input"));
    }

    #[test]
    fn test_own_words() {
        let mut modal = Modal::new(ModalContext::OwnWords);
        assert!(!modal.is_unfinished());
        for c in "¡olé!\n漢字 x2\u{7}".chars() {
            modal.handle_input(c);
        }
        assert_eq!(modal.get_value(), Ok("¡olé! 漢字 x2".to_string()));
        for _ in 0..4 {
            modal.handle_backspace();
        }
        assert_eq!(modal.get_value(), Ok("¡olé! 漢".to_string()));
    }

    #[test]
    fn own_words_limit_counts_words_even_in_a_long_paste_or_prefilled_test() {
        let words = "café ".repeat(MAX_CUSTOM_WORD_COUNT);
        let mut config = Config::default();
        config.use_own_words(words.clone());
        let mut pasted = Modal::new(ModalContext::OwnWords);
        for c in words.chars() {
            pasted.handle_input(c);
        }
        let prefilled = Modal::with_current(ModalContext::OwnWords, &config);
        for mut modal in [pasted, prefilled] {
            assert_eq!(modal.get_value().unwrap(), words);
            for c in "\u{200b} \t".chars() {
                modal.handle_input(c);
            }
            assert!(!modal.is_unfinished());
            modal.handle_input('猫');
            assert!(modal.is_unfinished());
            assert!(modal.get_value().is_err());
            assert!(modal.buffer.as_ref().unwrap().input.ends_with('猫'));
            modal.handle_backspace();
            assert!(!modal.is_unfinished());
            assert_eq!(modal.get_value().unwrap().trim_end(), words.trim_end());
        }
    }

    #[test]
    fn own_words_are_validated_as_they_will_appear_in_the_test() {
        let mut modal = Modal::new(ModalContext::OwnWords);
        for c in "\u{200b} \u{301}".chars() {
            modal.handle_input(c);
        }
        assert!(modal.get_value().is_err());
        assert!(modal.is_unfinished());
        for c in "cafe\u{301} \u{200b}猫".chars() {
            modal.handle_input(c);
        }
        assert_eq!(modal.get_value().unwrap(), "café 猫");
    }

    #[test]
    fn test_shows_what_is_set() {
        let mut config = Config::default();
        config.change_mode(Mode::with_time(45)).unwrap();
        let placeholder = |ctx, config: &Config| {
            let buffer = Modal::with_current(ctx, config).buffer.unwrap();
            assert!(buffer.input.is_empty());
            buffer.placeholder
        };
        assert_eq!(placeholder(ModalContext::CustomTime, &config), "45");
        assert_eq!(placeholder(ModalContext::CustomWordCount, &config), "");
        config.use_own_words("a b c".to_string());
        let modal = Modal::with_current(ModalContext::OwnWords, &config);
        assert_eq!(modal.get_value(), Ok("a b c".to_string()));
    }
}
