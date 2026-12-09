use gpui::{AnyElement, KeyBinding, SharedString};

use crate::{
    actions::*,
    theme::{Palette, Theme, Vibrancy},
};

use super::text_field::{
    Backspace as TextBackspace, Copy as TextCopy, Cut as TextCut, Delete as TextDelete,
    End as TextEnd, Home as TextHome, Left as TextLeft, Paste as TextPaste, Right as TextRight,
    SelectAll as TextSelectAll, SelectLeft as TextSelectLeft, SelectRight as TextSelectRight,
};

pub struct ThemeEntry {
    pub id: &'static str,
    pub label: &'static str,
    pub factory: fn(Vibrancy, f32) -> Palette,
}

pub trait ThemeRegistry {
    fn register(&mut self, entry: ThemeEntry);
    fn themes(&self) -> &[ThemeEntry];

    /// Palette factory lookup. Kept as the extension point for plugins that
    /// register custom themes; the built-in reader drives palettes through
    /// `Palette::mix` instead.
    #[allow(dead_code)]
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
            .filter(|binding| cfg!(target_os = "macos") || !binding.keymap.starts_with("cmd-"))
            // Bare letter keys (n/p/g) must not be static bindings: on
            // Windows the binding dispatch happens before the IME, so a
            // static binding swallows pinyin keystrokes mid-composition.
            // They stay listed for display and are handled by a key listener.
            .filter(|binding| !is_bare_letter(binding.keymap))
            .map(|binding| (binding.build)())
            .collect()
    }
}

/// `n`, `p`, `g`, `shift-g` style single-letter keymaps.
pub(crate) fn is_bare_letter(keymap: &str) -> bool {
    let key = keymap.strip_prefix("shift-").unwrap_or(keymap);
    key.len() == 1
        && key
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic())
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
            builtin("ctrl-1", || {
                KeyBinding::new("ctrl-1", FitPage, Some("Swiftleaf"))
            }),
            builtin("cmd-1", || {
                KeyBinding::new("cmd-1", FitPage, Some("Swiftleaf"))
            }),
            builtin("ctrl-2", || {
                KeyBinding::new("ctrl-2", FitWidth, Some("Swiftleaf"))
            }),
            builtin("cmd-2", || {
                KeyBinding::new("cmd-2", FitWidth, Some("Swiftleaf"))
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
            builtin("copy-page", || {
                KeyBinding::new("ctrl-c", CopyPageText, Some("Swiftleaf"))
            }),
            builtin("copy-page-cmd", || {
                KeyBinding::new("cmd-c", CopyPageText, Some("Swiftleaf"))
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
            builtin("v", || KeyBinding::new("v", TextTool, Some("Swiftleaf"))),
            builtin("h", || KeyBinding::new("h", HandTool, Some("Swiftleaf"))),
            builtin("enter", || {
                KeyBinding::new("enter", ConfirmSearch, Some("SearchField"))
            }),
            builtin("escape", || {
                KeyBinding::new("escape", CancelSearch, Some("SearchField"))
            }),
            builtin("enter", || {
                KeyBinding::new("enter", ConfirmPassword, Some("PasswordField"))
            }),
            builtin("escape", || {
                KeyBinding::new("escape", CancelPassword, Some("PasswordField"))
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
            builtin("ctrl-,", || {
                KeyBinding::new("ctrl-,", ToggleSettings, Some("Swiftleaf"))
            }),
            builtin("cmd-,", || {
                KeyBinding::new("cmd-,", ToggleSettings, Some("Swiftleaf"))
            }),
            builtin("ctrl-p", || {
                KeyBinding::new("ctrl-p", Print, Some("Swiftleaf"))
            }),
            builtin("cmd-p", || {
                KeyBinding::new("cmd-p", Print, Some("Swiftleaf"))
            }),
            builtin("ctrl-shift-e", || {
                KeyBinding::new("ctrl-shift-e", ExportPage, Some("Swiftleaf"))
            }),
            builtin("cmd-shift-e", || {
                KeyBinding::new("cmd-shift-e", ExportPage, Some("Swiftleaf"))
            }),
            builtin("ctrl-r", || {
                KeyBinding::new("ctrl-r", Rotate, Some("Swiftleaf"))
            }),
            builtin("cmd-r", || {
                KeyBinding::new("cmd-r", Rotate, Some("Swiftleaf"))
            }),
            builtin("ctrl-alt-m", || {
                KeyBinding::new("ctrl-alt-m", ToggleMode, Some("Swiftleaf"))
            }),
            builtin("cmd-alt-m", || {
                KeyBinding::new("cmd-alt-m", ToggleMode, Some("Swiftleaf"))
            }),
            builtin("ctrl-b", || {
                KeyBinding::new("ctrl-b", ToggleSidebar, Some("Swiftleaf"))
            }),
            builtin("cmd-b", || {
                KeyBinding::new("cmd-b", ToggleSidebar, Some("Swiftleaf"))
            }),
            builtin("ctrl-shift-f", || {
                KeyBinding::new("ctrl-shift-f", ToggleSearch, Some("Swiftleaf"))
            }),
            builtin("cmd-shift-f", || {
                KeyBinding::new("cmd-shift-f", ToggleSearch, Some("Swiftleaf"))
            }),
            builtin("ctrl-alt-v", || {
                KeyBinding::new("ctrl-alt-v", ToggleVibrancy, Some("Swiftleaf"))
            }),
            builtin("cmd-alt-v", || {
                KeyBinding::new("cmd-alt-v", ToggleVibrancy, Some("Swiftleaf"))
            }),
            builtin("f3", || KeyBinding::new("f3", NextHit, Some("Swiftleaf"))),
            builtin("shift-f3", || {
                KeyBinding::new("shift-f3", PreviousHit, Some("Swiftleaf"))
            }),
            builtin("ctrl-shift-=", || {
                KeyBinding::new("ctrl-shift-=", ZoomIn, Some("Swiftleaf"))
            }),
            builtin("cmd-shift-=", || {
                KeyBinding::new("cmd-shift-=", ZoomIn, Some("Swiftleaf"))
            }),
            builtin("backspace", || {
                KeyBinding::new("backspace", TextBackspace, Some("TextField"))
            }),
            builtin("delete", || {
                KeyBinding::new("delete", TextDelete, Some("TextField"))
            }),
            builtin("left", || {
                KeyBinding::new("left", TextLeft, Some("TextField"))
            }),
            builtin("right", || {
                KeyBinding::new("right", TextRight, Some("TextField"))
            }),
            builtin("shift-left", || {
                KeyBinding::new("shift-left", TextSelectLeft, Some("TextField"))
            }),
            builtin("shift-right", || {
                KeyBinding::new("shift-right", TextSelectRight, Some("TextField"))
            }),
            builtin("home", || {
                KeyBinding::new("home", TextHome, Some("TextField"))
            }),
            builtin("end", || KeyBinding::new("end", TextEnd, Some("TextField"))),
            builtin("ctrl-a", || {
                KeyBinding::new("ctrl-a", TextSelectAll, Some("TextField"))
            }),
            builtin("cmd-a", || {
                KeyBinding::new("cmd-a", TextSelectAll, Some("TextField"))
            }),
            builtin("ctrl-c", || {
                KeyBinding::new("ctrl-c", TextCopy, Some("TextField"))
            }),
            builtin("cmd-c", || {
                KeyBinding::new("cmd-c", TextCopy, Some("TextField"))
            }),
            builtin("ctrl-x", || {
                KeyBinding::new("ctrl-x", TextCut, Some("TextField"))
            }),
            builtin("cmd-x", || {
                KeyBinding::new("cmd-x", TextCut, Some("TextField"))
            }),
            builtin("ctrl-v", || {
                KeyBinding::new("ctrl-v", TextPaste, Some("TextField"))
            }),
            builtin("cmd-v", || {
                KeyBinding::new("cmd-v", TextPaste, Some("TextField"))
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

#[cfg(test)]
mod tests {
    use super::CommandStore;

    #[test]
    fn fit_commands_have_key_bindings() {
        let store = CommandStore::with_builtins();
        let names: Vec<_> = store
            .commands
            .iter()
            .filter(|binding| matches!(binding.keymap, "ctrl-1" | "cmd-1" | "ctrl-2" | "cmd-2"))
            .map(|binding| binding.name().to_string())
            .collect();
        assert_eq!(
            names,
            [
                "swiftleaf::FitPage",
                "swiftleaf::FitPage",
                "swiftleaf::FitWidth",
                "swiftleaf::FitWidth",
            ]
        );
    }
}
