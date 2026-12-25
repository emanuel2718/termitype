//! Benchmarks of what happens inside of the app. `tty.rs` measures it from the outside.

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use std::hint::black_box;
use termitype::{
    app::App,
    builders::lexicon_builder::LexiconBuilder,
    config::{Config, Mode},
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
    for (name, mode) in [
        ("time_30", Mode::with_time(30)),
        ("words_5000", Mode::with_words(5000)),
    ] {
        let mut app = App::new(&config(mode));
        let mut screen = Screen::new(120, 40);
        let mut renderer = Renderer::default();
        let mut output = Vec::with_capacity(1 << 16);
        group.bench_function(name, |b| {
            b.iter(|| {
                if app.tracker.current_pos + 1 >= app.tracker.tokens.len() {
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
    for (width, height) in [(80, 24), (200, 60)] {
        let mut app = App::new(&config(Mode::with_time(30)));
        let mut renderer = Renderer::default();
        group.bench_function(format!("{width}x{height}"), |b| {
            b.iter_batched(
                || Screen::new(width, height),
                |mut screen| {
                    renderer.render(&mut screen, &mut app);
                    screen
                },
                BatchSize::SmallInput,
            )
        });
    }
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
    bench_lexicon,
    bench_themes
);
criterion_main!(benches);
