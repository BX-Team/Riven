use gpui::{App, Pixels, Point, Window};
use moonglass::{MenuEntry, context_menu};

/// Opens a right-click menu at the pointer, replacing one already open.
pub fn open(position: Point<Pixels>, entries: Vec<MenuEntry>, window: &mut Window, cx: &mut App) {
    // Else the same press goes on to focus the view under it, and the menu hears no keys.
    window.prevent_default();
    context_menu::open(position, entries, window, cx);
}
