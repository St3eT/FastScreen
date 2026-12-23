#![windows_subsystem = "windows"]

use fastscreen::app::{self, News};
use fastscreen::log::log;
use fastscreen::platform::{install, shell, system};
use fastscreen::{args, update};

fn main() {
    let updated = args::has(args::UPDATED);
    let background = updated || args::has(args::BACKGROUND);
    let news = if updated { Some(News::Updated) } else { args::has(args::INSTALLED).then_some(News::Installed) };
    std::panic::set_hook(Box::new(|p| log(&format!("crash: {p}"))));
    system::set_dpi_awareness();
    if args::has(args::UNINSTALL) {
        install::uninstall();
        return;
    }
    if !updated && !args::has(args::PORTABLE) && install::hand_over(background) {
        return;
    }
    update::clean_up(args::value(args::UPDATED).and_then(|id| id.parse().ok()));
    if !shell::claim(background) {
        return;
    }
    if let Err(e) = app::run(background, news) {
        log(&format!("start failed: {e}"));
    }
}
