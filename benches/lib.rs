//! Benchmarks of what happens inside of the app. `tty.rs` measures it from the outside.

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use std::hint::black_box;
use termitype::{
    app::App,
    builders::lexicon_builder::LexiconBuilder,
    config::{Config, Mode},
    menu::MenuMotion,
    palette::Palette,
    theme,
    tui::{renderer::Renderer, screen::Screen},
};

fn config(mode: Mode) -> Config {
    let mut config = Config::default();
    config.change_mode(mode).unwrap();
    config
}

/// Everything between a decoded key press and the write to the terminal
fn bench_typing(c: &mut Criterion) {
    let mut group = c.benchmark_group("typing");
    for (name, mode, limit) in [
        // At 120 wpm a 30-second test has 300 characters. Without a clock tick the timed
        // test would keep extending its text and replay throughout the benchmark.
        ("time_30", Mode::with_time(30), 300),
        ("words_5000", Mode::with_words(5000), usize::MAX),
    ] {
        let mut app = App::new(&config(mode));
        let mut screen = Screen::new(120, 40);
        let mut renderer = Renderer::default();
        let mut output = Vec::with_capacity(1 << 16);
        group.bench_function(name, |b| {
            b.iter(|| {
                if app.tracker.current_pos >= limit
                    || app.tracker.current_pos + 1 >= app.tracker.tokens.len()
                {
                    app.restart().unwrap();
                }
                let key = app.tracker.tokens[app.tracker.current_pos].target;
                app.type_char(black_box(key));
                renderer.render(&mut screen, &mut app);
                output.clear();
                screen.flush(&mut output).unwrap();
            })
        });
    }
    group.finish();
}

fn bench_full_redraw(c: &mut Criterion) {
    let mut group = c.benchmark_group("full_redraw");
    for (width, height) in [(80, 24), (200, 60), (250, 80)] {
        let mut app = App::new(&config(Mode::with_time(30)));
        let mut renderer = Renderer::default();
        let mut output = Vec::with_capacity(1 << 16);
        group.bench_function(format!("{width}x{height}"), |b| {
            b.iter_batched(
                || Screen::new(width, height),
                |mut screen| {
                    renderer.render(&mut screen, &mut app);
                    output.clear();
                    screen.flush(&mut output).unwrap();
                    screen
                },
                BatchSize::LargeInput,
            )
        });
    }
    group.finish();
}

/// Another picture next to the results, up to the write to the terminal
fn bench_pictures(c: &mut Criterion) {
    let mut group = c.benchmark_group("pictures");
    for (width, height) in [(80, 24), (200, 60), (250, 80)] {
        let mut config = config(Mode::with_words(3));
        config.change_results_variant(termitype::variants::ResultsVariant::Neofetch);
        let mut app = App::new(&config);
        while !app.tracker.check_completion() {
            let key = app.tracker.tokens[app.tracker.current_pos].target;
            app.type_char(key);
        }
        let mut screen = Screen::new(width, height);
        let mut renderer = Renderer::default();
        let mut output = Vec::with_capacity(1 << 16);
        let mut names = termitype::ascii::list_ascii().into_iter().cycle();
        group.bench_function(format!("{width}x{height}"), |b| {
            b.iter(|| {
                app.config.change_ascii_art(names.next().unwrap());
                renderer.render(&mut screen, &mut app);
                output.clear();
                screen.flush(&mut output).unwrap();
            })
        });
    }
    group.finish();
}

/// A key press while searching in the command palette, with the frame that shows the answer
fn bench_menu_search(c: &mut Criterion) {
    let config = config(Mode::with_time(30));
    let mut app = App::new(&config);
    let has_result = false;
    app.palette = Some(Palette::new(&config, has_result));
    let mut screen = Screen::new(80, 24);
    let mut renderer = Renderer::default();
    let mut output = Vec::with_capacity(1 << 16);
    let mut group = c.benchmark_group("menu_search");
    // one key press after the other, there and back again
    let mut keys = "dark\u{8}\u{8}\u{8}\u{8}".chars().cycle();
    group.bench_function("typing", |b| {
        b.iter(|| {
            let palette = app.palette.as_mut().unwrap();
            match keys.next().unwrap() {
                '\u{8}' => palette.backspace(),
                chr => palette.type_char(chr),
            }
            renderer.render(&mut screen, &mut app);
            output.clear();
            screen.flush(&mut output).unwrap();
        })
    });
    group.bench_function("typo", |b| {
        b.iter(|| {
            let palette = app.palette.as_mut().unwrap();
            palette.clear();
            "catpuccin mocah"
                .chars()
                .for_each(|chr| palette.type_char(chr));
        })
    });
    group.bench_function("opening", |b| b.iter(|| Palette::new(&config, has_result)));
    app.palette.as_mut().unwrap().clear();
    app.palette.as_mut().unwrap().type_char('e');
    group.bench_function("moving", |b| {
        b.iter(|| {
            app.palette.as_mut().unwrap().navigate(MenuMotion::Down);
            renderer.render(&mut screen, &mut app);
            output.clear();
            screen.flush(&mut output).unwrap();
        })
    });
    group.finish();
}

fn bench_lexicon(c: &mut Criterion) {
    let mut builder = LexiconBuilder::new();
    let mut group = c.benchmark_group("lexicon");
    for (name, mode) in [
        ("time_30", Mode::with_time(30)),
        ("words_50", Mode::with_words(50)),
        ("words_5000", Mode::with_words(5000)),
    ] {
        let config = config(mode);
        group.bench_function(name, |b| {
            b.iter(|| builder.generate_test(black_box(&config)))
        });
    }
    group.finish();
}

fn bench_themes(c: &mut Criterion) {
    let themes = theme::available_themes();
    let mut names = themes.iter().cycle();
    c.bench_function("theme_switching", |b| {
        b.iter(|| theme::set_as_preview_theme(names.next().unwrap()))
    });
}

criterion_group!(
    benches,
    bench_typing,
    bench_full_redraw,
    bench_pictures,
    bench_menu_search,
    bench_lexicon,
    bench_themes
);
criterion_main!(benches);
