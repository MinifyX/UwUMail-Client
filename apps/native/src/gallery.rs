//! The component gallery (`cargo run -p uwumail-native --bin gallery`): every component in one
//! window. `--shots <dir>` saves the gallery in all four themes, plus the menu, a dialog and a
//! sheet, as PNG files and quits. Theme, motion and form come from the environment as in the app
//! (`look`), `UWUMAIL_NYU_DIR` brings Nyu.

use std::cell::Cell;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use slint::ComponentHandle;

use crate::look::{Look, THEMES};
use crate::{GalleryWindow, Metrics, Motion, Tokens};

pub fn run() -> Result<(), Box<dyn Error>> {
    let shots = shots_dir(std::env::args().skip(1));
    let ui = GalleryWindow::new()?;
    let look = Look::from_env();
    let tokens = ui.global::<Tokens>();
    tokens.set_theme(look.theme_for(tokens.get_theme()));
    ui.global::<Motion>().set_reduced(look.reduced_motion || shots.is_some());
    if let Some(form) = look.form {
        ui.global::<Metrics>().set_touch(form.touch());
        let (width, height) = form.size();
        ui.window().set_size(slint::LogicalSize::new(width, height));
    }
    if let Ok(dir) = std::env::var("UWUMAIL_NYU_DIR") {
        ui.set_nyu(crate::nyu_pose(&dir, "schlaeft"));
    }
    ui.on_theme_changed({
        let weak = ui.as_weak();
        move |_| {
            if let Some(ui) = weak.upgrade() {
                crate::follow_theme(ui.window(), &ui.global::<Tokens>());
            }
        }
    });
    let weak = ui.as_weak();
    slint::Timer::single_shot(Duration::ZERO, move || {
        if let Some(ui) = weak.upgrade() {
            crate::follow_theme(ui.window(), &ui.global::<Tokens>());
        }
    });

    // Kept alive until the window closes.
    let _timer = shots.map(|dir| shoot(&ui, dir));
    ui.run()?;
    Ok(())
}

/// `--shots <dir>` from the arguments.
fn shots_dir(mut args: impl Iterator<Item = String>) -> Option<PathBuf> {
    while let Some(arg) = args.next() {
        if arg == "--shots" {
            return args.next().map(PathBuf::from);
        }
    }
    None
}

/// What one picture shows: a theme, and which overlay is open.
#[derive(Clone, Copy)]
enum Scene {
    Page(i32),
    Menu(i32),
    Dialog(i32),
    Sheet(i32),
}

impl Scene {
    fn file(self) -> String {
        match self {
            Scene::Page(theme) => format!("gallery-{}.png", THEMES[theme as usize]),
            Scene::Menu(theme) => format!("menu-{}.png", THEMES[theme as usize]),
            Scene::Dialog(theme) => format!("dialog-{}.png", THEMES[theme as usize]),
            Scene::Sheet(theme) => format!("sheet-{}.png", THEMES[theme as usize]),
        }
    }
}

const SCENES: [Scene; 9] = [
    Scene::Page(0),
    Scene::Page(1),
    Scene::Page(2),
    Scene::Page(3),
    Scene::Menu(0),
    Scene::Menu(1),
    Scene::Dialog(0),
    Scene::Dialog(3),
    Scene::Sheet(1),
];

/// Every 600 ms: set up the next scene, then take its picture on the following tick.
fn shoot(ui: &GalleryWindow, dir: PathBuf) -> slint::Timer {
    let _ = std::fs::create_dir_all(&dir);
    let step = Rc::new(Cell::new(0usize));
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(600), move || {
        let Some(ui) = weak.upgrade() else { return };
        let n = step.get();
        step.set(n + 1);
        let Some(&scene) = SCENES.get(n / 2) else {
            let _ = slint::quit_event_loop();
            return;
        };
        if n.is_multiple_of(2) {
            ui.invoke_close_overlays();
            let theme = match scene {
                Scene::Page(t) | Scene::Menu(t) | Scene::Dialog(t) | Scene::Sheet(t) => t,
            };
            ui.global::<Tokens>().set_theme(theme);
            crate::follow_theme(ui.window(), &ui.global::<Tokens>());
            match scene {
                Scene::Page(_) => {}
                Scene::Menu(_) => ui.invoke_open_menu(),
                Scene::Dialog(_) => ui.invoke_open_dialog(),
                Scene::Sheet(_) => ui.invoke_open_sheet(),
            }
        } else {
            let path = dir.join(scene.file());
            match save_snapshot(ui.window(), &path) {
                Ok(()) => eprintln!("gallery: {}", path.display()),
                Err(err) => eprintln!("gallery: {}: {err}", path.display()),
            }
        }
    });
    timer
}

/// Renders the window (with its popups) into a PNG file.
pub fn save_snapshot(window: &slint::Window, path: &Path) -> Result<(), Box<dyn Error>> {
    let pixels = window.take_snapshot()?;
    image::save_buffer(path, pixels.as_bytes(), pixels.width(), pixels.height(), image::ColorType::Rgba8)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>().into_iter();
        assert_eq!(shots_dir(args(&["--shots", "out"])), Some(PathBuf::from("out")));
        assert_eq!(shots_dir(args(&["--shots"])), None);
        assert_eq!(shots_dir(args(&[])), None);
    }

    #[test]
    fn every_scene_has_its_own_file() {
        let mut files: Vec<_> = SCENES.iter().map(|s| s.file()).collect();
        files.sort();
        files.dedup();
        assert_eq!(files.len(), SCENES.len());
    }
}
