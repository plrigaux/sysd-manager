pub mod app_window;
pub mod clean_dialog;
pub mod control_action_dialog;
pub mod creator;
// pub mod delete_unit_file_dialog;
pub mod grid_cell;
pub mod info_window;
pub mod journal;
pub mod kill_panel;
pub mod menu_button;
pub mod preferences;
pub mod signals_dialog;
pub mod systemd_manager;
pub mod text_search;
pub mod unit_control_panel;
pub mod unit_dependencies_panel;
pub(crate) mod unit_file_delete;
pub mod unit_file_panel;
pub mod unit_list;
pub mod unit_properties_selector;
pub mod unit_status;

use crate::{
    systemd::{BootFilter, data::UnitInfo},
    utils::palette::{dark_blue, dark_green, dark_red},
};
use adw::prelude::AdwDialogExt;
use base::consts::{FAVORITE_ICON_FILLED, FAVORITE_ICON_OUTLINE, GREEN, RED};
use gettextrs::pgettext;
use glib::object::{Cast, CastNone, IsA};
use gtk::{gdk, pango::FontDescription, prelude::*};
use regex::Regex;
use std::borrow::Cow;
pub(crate) use std::{rc::Rc, sync::OnceLock};
use systemd::format2;
use tracing::{debug, info};

pub enum InterPanelMessage<'a> {
    Font(Option<&'a FontDescription>),
    FontProvider(Option<&'a gtk::CssProvider>, Option<&'a gtk::CssProvider>),
    IsDark(bool),
    PanelVisible(bool),
    NewStyleScheme(Option<&'a str>),
    FileLineNumber(bool),
    UnitChange(Option<&'a UnitInfo>),
    Refresh(Option<&'a UnitInfo>),
    JournalFilterBoot(BootFilter),
    EnableUnit(UnitInfo, Rc<Box<dyn Fn()>>),
    DisableUnit(UnitInfo, Rc<Box<dyn Fn()>>),
    ReenableUnit(UnitInfo, Rc<Box<dyn Fn()>>),
    MaskUnit(&'a gtk::Button, &'a UnitInfo),
    UnMaskUnit(&'a gtk::Button, &'a UnitInfo),
}

pub fn set_favorite_info(is_favorite: bool, unit: &Option<UnitInfo>) -> (&str, String) {
    let (favorite_icon, tooltip) = if is_favorite {
        (
            FAVORITE_ICON_FILLED,
            //tooltip for action button
            pgettext("controls", "Remove {} from Favorites"),
        )
    } else {
        (
            FAVORITE_ICON_OUTLINE,
            //tooltip for action button
            pgettext("controls", "Add {} to Favorites"),
        )
    };

    let unit_txt = format!(
        "<unit>{}</unit>",
        unit.as_ref()
            .map(|u| u.primary())
            .unwrap_or("Unit".to_owned())
    );

    let unit_txt = replace_tags(&unit_txt);
    let tooltip = format2!(tooltip, unit_txt);
    (favorite_icon, tooltip)
}

pub fn toast_regex() -> &'static Regex {
    static TOAST_REGEX: OnceLock<Regex> = OnceLock::new();
    TOAST_REGEX
        .get_or_init(|| Regex::new(r"<(\w+).*?>(.*?)</(\w+?)>").expect("Rexgex compile error"))
}

pub fn replace_tags(message: &str) -> Cow<'_, str> {
    debug!("{message}");
    let re = toast_regex();

    let mut i: usize = 0;
    let mut captures = re.captures_iter(message).peekable();
    if captures.peek().is_some() {
        let mut out = String::with_capacity(message.len() * 2);
        for capture in captures {
            let m = capture.get(0).unwrap();
            out.push_str(&message[i..m.start()]);

            let tag = &capture[1];
            match tag {
                "unit" => {
                    tag_unit(&mut out, &capture[2]);
                }

                RED => {
                    out.push_str("<span fgcolor='");
                    out.push_str(dark_red().get_color());
                    out.push_str("'>");
                    out.push_str(&capture[2]);
                    out.push_str("</span>");
                }

                GREEN => {
                    out.push_str("<span fgcolor='");
                    out.push_str(dark_green().get_color());
                    out.push_str("'>");
                    out.push_str(&capture[2]);
                    out.push_str("</span>");
                }
                _ => {
                    out.push_str(&capture[0]);
                }
            }
            i = m.end();
        }

        out.push_str(&message[i..message.len()]);
        debug!("{out}");
        Cow::from(out)
    } else {
        Cow::from(message)
    }
}

pub(super) fn add_toast_message(
    message: &str,
    use_markup: bool,
    action: Option<(&str, String, bool)>,
    toast_overlay: &adw::ToastOverlay,
) {
    let msg = if use_markup {
        replace_tags(message)
    } else {
        Cow::from(message)
    };

    let toast = adw::Toast::builder()
        .title(msg)
        .use_markup(use_markup)
        .build();

    if let Some((action_name, ref button_label, user_session)) = action {
        info!("Toast action {:?} user_session {user_session}", action);
        toast.set_action_name(Some(action_name));
        toast.set_action_target_value(Some(&user_session.to_variant()));
        toast.set_button_label(Some(button_label));
    }

    toast_overlay.add_toast(toast)
}

fn tag_unit(out: &mut String, unit_name: &str) {
    out.push_str("<span fgcolor='");
    out.push_str(dark_blue().get_color());
    out.push_str("' font_family='monospace' size='larger' weight='bold'>");
    out.push_str(unit_name);
    out.push_str("</span>");
}

pub fn highlight_unit_text(unit_name: &str) -> String {
    let mut out = String::new();
    tag_unit(&mut out, unit_name);
    out
}

pub fn close_window_shortcut(window: &impl IsA<gtk::Widget>) {
    let shortcut_controller = gtk::ShortcutController::new();
    let trigger = gtk::ShortcutTrigger::parse_string("<Ctrl>w");
    let trigger_esc = gtk::ShortcutTrigger::parse_string("Escape");
    let action = gtk::CallbackAction::new(|widget, _| {
        if let Some(window) = widget.downcast_ref::<adw::Window>() {
            window.close();
        } else if let Some(dialog) = widget.downcast_ref::<adw::Dialog>() {
            dialog.close();
        }
        glib::Propagation::Proceed
    });

    let shortcut = gtk::Shortcut::new(trigger, Some(action.clone()));
    shortcut_controller.add_shortcut(shortcut);
    let shortcut = gtk::Shortcut::new(trigger_esc, Some(action));
    shortcut_controller.add_shortcut(shortcut);
    window.add_controller(shortcut_controller);
}

pub fn close_window_shortcut_no_escape(window: &impl IsA<gtk::Widget>) {
    let shortcut_controller = gtk::ShortcutController::new();
    let trigger = gtk::ShortcutTrigger::parse_string("<Ctrl>w");
    let action = gtk::CallbackAction::new(|widget, _| {
        if let Some(window) = widget.downcast_ref::<adw::Window>() {
            window.close();
        } else if let Some(dialog) = widget.downcast_ref::<adw::Dialog>() {
            dialog.close();
        }
        glib::Propagation::Proceed
    });

    let shortcut = gtk::Shortcut::new(trigger, Some(action.clone()));
    shortcut_controller.add_shortcut(shortcut);
    window.add_controller(shortcut_controller);
}

pub fn clear_on_escape() -> gtk::EventControllerKey {
    let event_controller = gtk::EventControllerKey::new();

    event_controller.connect_key_released(|controller, key, _keycode, _state| {
        if key == gdk::Key::Escape
            && let Some(search_entry) = controller.widget().and_downcast_ref::<gtk::Editable>()
        {
            search_entry.set_text("");
        }
    });

    event_controller
}

pub fn grab_focus_on_search_entry(search_entry: &gtk::SearchEntry) {
    search_entry.select_region(0, -1);
    search_entry.grab_focus();
}

fn find_child_by_name<T: IsA<gtk::Widget>>(
    parent: &impl IsA<gtk::Widget>,
    name: &str,
) -> Option<T> {
    // Check if the current widget matches the name
    let widget = parent.as_ref();
    if widget.buildable_id().as_deref() == Some(name) {
        return widget.downcast_ref::<T>().cloned();
    }

    // Iterate through the immediate children
    let mut child = widget.first_child();
    while let Some(ref c) = child {
        if let Some(found) = find_child_by_name::<T>(c, name) {
            return Some(found);
        }
        child = c.next_sibling(); // Move to the next sibling
    }

    None
}
