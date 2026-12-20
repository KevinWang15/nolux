//! Touch-first components. Keep these available on every target so the same
//! view can run on a phone, in the playground, and in headless tests.
//! Cross-platform controls and gesture recognition stay in their shared modules.
//!
//! - Wrap scrolling views in [`pull_to_refresh`]. Inside vertical lists, use
//!   `restrict_scroll_to_axis()` so [`swipe_actions`] and [`swipe_pager`] can take
//!   horizontal drags. Give each row a stable ID, including after reordering.
//! - Place [`bottom_sheet`], [`action_sheet`], [`floating_action_button`] and
//!   [`snackbar`] last inside a sized, relative container. Keep closed sheets
//!   mounted for dismissal animations and focus restoration.
//! - The owner holds selected indices, list order and open state. Gesture
//!   progress, animations and scroll handles belong to the component.
//!
//! - Build screens with [`mobile_scaffold`], [`bottom_navigation`] and
//!   [`adaptive_split_view`]. The caller retains selection and each tab's stack.
//! - Share a [`crate::ScrollHandle`] between the scrolling parent and
//!   [`ReorderableList::auto_scroll`] to move rows beyond the viewport.
//! - Use the existing [`super::input`], [`super::text_box`] and [`super::selectable_text`]
//!   for touch selection. They use the editor's existing selection and clipboard.
//! - iOS provides haptics. Embedders with an external platform implementation
//!   can use [`crate::Window::set_haptic_handler`] to forward each semantic cue
//!   to their platform's system feedback API. Other platforms silently skip it.
//!
//! Run `cargo run -p gpui_playground -- --page=mobile` for interactive examples.

mod actions;
mod bars;
mod edge;
mod gallery;
mod grouped;
mod hold;
mod keyboard;
mod layout;
mod motion;
mod overlays;
mod pages;
mod pickers;
mod pull_to_refresh;
mod sheet;
mod zoom;

pub use actions::{MobileAction, SwipeActions, SwipeGroup, swipe_actions};
pub use bars::{
    BottomNavigation, KeyboardAccessory, SelectionMode, bottom_navigation, keyboard_accessory,
    selection_mode, selection_row,
};
pub use edge::EdgeAutoScroll;
pub use gallery::{SwipeableGallery, swipeable_gallery};
pub use grouped::{GroupedList, GroupedRow, grouped_list, grouped_row};
pub use hold::{LongPressMenu, ReorderableList, long_press_menu, reorderable_list};
pub use keyboard::{KeyboardAvoidingView, keyboard_avoiding_view};
pub use layout::{
    AdaptiveSplitView, CollapsibleHeader, MobileScaffold, adaptive_split_view, collapsible_header,
    mobile_scaffold,
};
pub use overlays::{
    ActionSheet, FloatingActionButton, Snackbar, action_sheet, floating_action_button, snackbar,
};
pub use pages::{MobilePages, navigation_stack, swipe_pager};
pub use pickers::{SearchablePicker, WheelPicker, searchable_picker, wheel_picker};
pub use pull_to_refresh::{PullToRefresh, pull_to_refresh};
pub use sheet::{BottomSheet, bottom_sheet};
pub use zoom::{ZoomableView, zoomable_view};

#[cfg(test)]
mod tests;
