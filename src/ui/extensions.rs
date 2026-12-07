use gpui::{AnyElement, KeyBinding, SharedString};

use crate::{
    actions::*,
    theme::{Palette, Theme, Vibrancy},
};

pub struct ThemeEntry {
    pub id: &'static str,
    pub label: &'static str,
    pub factory: fn(Vibrancy, f32) -> Palette,
}

pub trait ThemeRegistry {
    fn register(&mut self, entry: ThemeEntry);
    fn themes(&self) -> &[ThemeEntry];

    fn palette_for(&self, id: &str, vibrancy: Vibrancy, opacity: f32) -> Option<Palette> {
        self.themes()
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| (entry.factory)(vibrancy, opacity))
    }
}

#[derive(Default)]
pub struct ThemeStore {
    entries: Vec<ThemeEntry>,
}

impl ThemeStore {
    pub fn with_builtins() -> Self {
        let mut store = Self::default();
        let builtins: [(Theme, &str, &str); 3] = [
            (Theme::Dark, "dark", "Dark"),
            (Theme::Light, "light", "Light"),
            (Theme::Contrast, "contrast", "Contrast"),
        ];
        for (theme, id, label) in builtins {
            store.register(ThemeEntry {
                id,
                label,
                factory: match theme {
                    Theme::Dark => |v, o| Palette::for_theme(Theme::Dark).with_vibrancy(v, o),
                    Theme::Light => |v, o| Palette::for_theme(Theme::Light).with_vibrancy(v, o),
                    Theme::Contrast => {
                        |v, o| Palette::for_theme(Theme::Contrast).with_vibrancy(v, o)
                    }
                },
            });
        }
        store
    }
}

impl ThemeRegistry for ThemeStore {
    fn register(&mut self, entry: ThemeEntry) {
        self.entries.retain(|existing| existing.id != entry.id);
        self.entries.push(entry);
    }

    fn themes(&self) -> &[ThemeEntry] {
        &self.entries
    }
}

pub struct CommandBinding {
    pub keymap: &'static str,
    pub build: fn() -> KeyBinding,
}

impl CommandBinding {
    pub fn name(&self) -> SharedString {
        (self.build)().action().name().to_string().into()
    }
}

pub trait CommandRegistry {
    fn register(&mut self, binding: CommandBinding);
    fn bindings(&self) -> &[CommandBinding];

    fn key_bindings(&self) -> Vec<KeyBinding> {
        self.bindings()
            .iter()
            .map(|binding| (binding.build)())
            .collect()
    }
}

#[derive(Default)]
pub struct CommandStore {
    commands: Vec<CommandBinding>,
}

impl CommandStore {
    pub fn with_builtins() -> Self {
        let mut store = Self::default();
        let commands: Vec<CommandBinding> = vec![
            builtin("ctrl-o", || {
                KeyBinding::new("ctrl-o", Open, Some("Swiftleaf"))
            }),
            builtin("cmd-o", || {
                KeyBinding::new("cmd-o", Open, Some("Swiftleaf"))
            }),
            builtin("ctrl-f", || {
                KeyBinding::new("ctrl-f", Search, Some("Swiftleaf"))
            }),
            builtin("cmd-f", || {
                KeyBinding::new("cmd-f", Search, Some("Swiftleaf"))
            }),
            builtin("ctrl-=", || {
                KeyBinding::new("ctrl-=", ZoomIn, Some("Swiftleaf"))
            }),
            builtin("cmd-=", || {
                KeyBinding::new("cmd-=", ZoomIn, Some("Swiftleaf"))
            }),
            builtin("ctrl--", || {
                KeyBinding::new("ctrl--", ZoomOut, Some("Swiftleaf"))
            }),
            builtin("cmd--", || {
                KeyBinding::new("cmd--", ZoomOut, Some("Swiftleaf"))
            }),
            builtin("ctrl-0", || {
                KeyBinding::new("ctrl-0", ResetZoom, Some("Swiftleaf"))
            }),
            builtin("cmd-0", || {
                KeyBinding::new("cmd-0", ResetZoom, Some("Swiftleaf"))
            }),
            builtin("alt-pageup", || {
                KeyBinding::new("alt-pageup", PreviousPage, Some("Swiftleaf"))
            }),
            builtin("alt-pagedown", || {
                KeyBinding::new("alt-pagedown", NextPage, Some("Swiftleaf"))
            }),
            builtin("cmd-pageup", || {
                KeyBinding::new("cmd-pageup", PreviousPage, Some("Swiftleaf"))
            }),
            builtin("cmd-pagedown", || {
                KeyBinding::new("cmd-pagedown", NextPage, Some("Swiftleaf"))
            }),
            builtin("alt-home", || {
                KeyBinding::new("alt-home", FirstPage, Some("Swiftleaf"))
            }),
            builtin("alt-end", || {
                KeyBinding::new("alt-end", LastPage, Some("Swiftleaf"))
            }),
            builtin("cmd-home", || {
                KeyBinding::new("cmd-home", FirstPage, Some("Swiftleaf"))
            }),
            builtin("cmd-end", || {
                KeyBinding::new("cmd-end", LastPage, Some("Swiftleaf"))
            }),
            builtin("ctrl-g", || {
                KeyBinding::new("ctrl-g", GotoPage, Some("Swiftleaf"))
            }),
            builtin("cmd-g", || {
                KeyBinding::new("cmd-g", GotoPage, Some("Swiftleaf"))
            }),
            builtin("ctrl-alt-c", || {
                KeyBinding::new("ctrl-alt-c", CopyPageText, Some("Swiftleaf"))
            }),
            builtin("cmd-alt-c", || {
                KeyBinding::new("cmd-alt-c", CopyPageText, Some("Swiftleaf"))
            }),
            builtin("ctrl-shift-z", || {
                KeyBinding::new("ctrl-shift-z", RedoAnnotation, Some("Swiftleaf"))
            }),
            builtin("cmd-shift-z", || {
                KeyBinding::new("cmd-shift-z", RedoAnnotation, Some("Swiftleaf"))
            }),
            builtin("ctrl-z", || {
                KeyBinding::new("ctrl-z", UndoAnnotation, Some("Swiftleaf"))
            }),
            builtin("cmd-z", || {
                KeyBinding::new("cmd-z", UndoAnnotation, Some("Swiftleaf"))
            }),
            builtin("ctrl-y", || {
                KeyBinding::new("ctrl-y", RedoAnnotation, Some("Swiftleaf"))
            }),
            builtin("cmd-y", || {
                KeyBinding::new("cmd-y", RedoAnnotation, Some("Swiftleaf"))
            }),
            builtin("ctrl-s", || {
                KeyBinding::new("ctrl-s", SaveDocument, Some("Swiftleaf"))
            }),
            builtin("cmd-s", || {
                KeyBinding::new("cmd-s", SaveDocument, Some("Swiftleaf"))
            }),
            builtin("ctrl-shift-s", || {
                KeyBinding::new("ctrl-shift-s", SaveDocumentAs, Some("Swiftleaf"))
            }),
            builtin("cmd-shift-s", || {
                KeyBinding::new("cmd-shift-s", SaveDocumentAs, Some("Swiftleaf"))
            }),
            builtin("ctrl-alt-d", || {
                KeyBinding::new("ctrl-alt-d", ToggleTheme, Some("Swiftleaf"))
            }),
            builtin("cmd-alt-d", || {
                KeyBinding::new("cmd-alt-d", ToggleTheme, Some("Swiftleaf"))
            }),
            builtin("escape", || {
                KeyBinding::new("escape", CancelAnnotation, Some("Swiftleaf"))
            }),
            builtin("enter", || {
                KeyBinding::new("enter", ConfirmAnnotationText, Some("Swiftleaf"))
            }),
            builtin("delete", || {
                KeyBinding::new("delete", DeleteAnnotation, Some("Swiftleaf"))
            }),
            builtin("n", || KeyBinding::new("n", NextPage, Some("Swiftleaf"))),
            builtin("p", || {
                KeyBinding::new("p", PreviousPage, Some("Swiftleaf"))
            }),
            builtin("g", || KeyBinding::new("g", FirstPage, Some("Swiftleaf"))),
            builtin("shift-g", || {
                KeyBinding::new("shift-g", LastPage, Some("Swiftleaf"))
            }),
            builtin("d", || KeyBinding::new("d", ToggleTheme, Some("Swiftleaf"))),
            builtin("enter", || {
                KeyBinding::new("enter", ConfirmSearch, Some("SearchField"))
            }),
            builtin("escape", || {
                KeyBinding::new("escape", CancelSearch, Some("SearchField"))
            }),
            builtin("enter", || {
                KeyBinding::new("enter", ConfirmPassword, Some("PasswordField"))
            }),
            builtin("enter", || {
                KeyBinding::new("enter", ConfirmPage, Some("PageField"))
            }),
            builtin("escape", || {
                KeyBinding::new("escape", CancelPage, Some("PageField"))
            }),
            builtin("escape", || {
                KeyBinding::new("escape", CloseSettings, Some("Settings"))
            }),
            builtin("ctrl-alt-t", || {
                KeyBinding::new("ctrl-alt-t", ToggleEditor, Some("Swiftleaf"))
            }),
            builtin("ctrl-shift-t", || {
                KeyBinding::new("ctrl-shift-t", ToggleToolbar, Some("Swiftleaf"))
            }),
            builtin("cmd-shift-t", || {
                KeyBinding::new("cmd-shift-t", ToggleToolbar, Some("Swiftleaf"))
            }),
            builtin("ctrl-i", || {
                KeyBinding::new("ctrl-i", ToggleInfo, Some("Swiftleaf"))
            }),
            builtin("cmd-i", || {
                KeyBinding::new("cmd-i", ToggleInfo, Some("Swiftleaf"))
            }),
            builtin("ctrl-alt-o", || {
                KeyBinding::new("ctrl-alt-o", EditorOpen, Some("Editor"))
            }),
            builtin("backspace", || {
                KeyBinding::new("backspace", EditorBackspace, Some("Editor"))
            }),
            builtin("delete", || {
                KeyBinding::new("delete", EditorDelete, Some("Editor"))
            }),
            builtin("left", || {
                KeyBinding::new("left", EditorLeft, Some("Editor"))
            }),
            builtin("right", || {
                KeyBinding::new("right", EditorRight, Some("Editor"))
            }),
            builtin("up", || KeyBinding::new("up", EditorUp, Some("Editor"))),
            builtin("down", || {
                KeyBinding::new("down", EditorDown, Some("Editor"))
            }),
            builtin("tab", || {
                KeyBinding::new("tab", EditorComplete, Some("Editor"))
            }),
            builtin("ctrl-enter", || {
                KeyBinding::new("ctrl-enter", EditorCompile, Some("Editor"))
            }),
        ];
        for command in commands {
            store.register(command);
        }
        store
    }

    pub fn commands(&self) -> &[CommandBinding] {
        &self.commands
    }
}

impl CommandRegistry for CommandStore {
    fn register(&mut self, binding: CommandBinding) {
        self.commands.push(binding);
    }

    fn bindings(&self) -> &[CommandBinding] {
        &self.commands
    }
}

fn builtin(keymap: &'static str, build: fn() -> KeyBinding) -> CommandBinding {
    CommandBinding { keymap, build }
}

pub trait PanelSection {
    fn id(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn render(&self, palette: Palette) -> AnyElement;
}

#[derive(Default)]
pub struct PanelStore {
    sections: Vec<Box<dyn PanelSection>>,
}

impl PanelStore {
    pub fn register(&mut self, section: Box<dyn PanelSection>) {
        self.sections
            .retain(|existing| existing.id() != section.id());
        self.sections.push(section);
    }

    pub fn sections(&self) -> &[Box<dyn PanelSection>] {
        &self.sections
    }
}
