use crate::widget::creator::{CreateUnitErr, UnitCreateType, UnitCreatorWindow};
use glib::object::IsA;
use regex::Regex;
use std::{borrow::Cow, collections::BTreeSet, path::Path};
use tracing::{debug, error, warn};

#[macro_export]
macro_rules! unit_name_prefix_construct {
    ($this:expr, $title:expr, $create_type:expr) => {
        let model = gio::ListStore::new::<$crate::widget::creator::dbus_level::DBusLevelSelect>();
        for item in $crate::widget::creator::dbus_level::DBusLevelSelect::list() {
            model.append(&item);
        }

        let expression = gtk::PropertyExpression::new(
            $crate::widget::creator::dbus_level::DBusLevelSelect::static_type(),
            None::<gtk::Expression>,
            "label",
        );

        $this.dbus_level_combo.set_model(Some(&model));
        $this.dbus_level_combo.set_expression(Some(expression));

        //Instance selector title for System or User Session
        let instance_title = pgettext("creator", "Instance mode");
        $this.dbus_level_combo.set_title(&instance_title);

        //Instance selector subtitle for System or User Session. The {} is the unit type title
        let instance_subtitle = systemd::format2!(
            pgettext("creator", "Create {} on System or User Session Instance"),
            $create_type.title()
        );
        $this.dbus_level_combo.set_subtitle(&instance_subtitle);

        $this.dbus_level_combo.connect_selected_notify(|row| {
            if let Some(item) =
                row.selected_item()
                    .and_downcast::<$crate::widget::creator::dbus_level::DBusLevelSelect>()
            {
                let key = item.key();
                row.activate_action(
                    $crate::widget::creator::ACTION_CREATOR_UNIT_BUS,
                    Some(&key.to_variant()),
                )
                .expect("Action must exist");
            }
        });

        let this = $this.downgrade();
        $this.unit_name_prefix_entry.connect_changed(move |_| {
            upgrade!(this).validate_entry_changed();
        });

        let this = $this.downgrade();
        $this.fix_name_button.connect_clicked(move |_b| {
            let this = upgrade!(this);
            let window = upgrade_opt!(this.window.get());
            window.fix_unit_name(&this.unit_name_prefix_entry)
        });

        let event_focus = gtk::EventControllerFocus::new();
        let this = $this.downgrade();
        event_focus.connect_leave(move |event| {
            if let Some(entry) = event.widget().and_downcast_ref::<adw::EntryRow>() {
                let text = entry.text();
                let text = text.trim();
                entry.set_text(text);
            }

            let this = upgrade!(this);
            this.validate();
        });

        event_focus.connect_enter(move |event| {
            if let Some(entry) = event.widget().and_downcast_ref::<adw::EntryRow>() {
                entry.select_region(0, -1);
            }
        });

        $this.unit_name_prefix_entry.add_controller(event_focus);

        let event_controller = $crate::widget::clear_on_escape();
        $this
            .unit_name_prefix_entry
            .add_controller(event_controller);

        $this.unit_name_prefix_entry.set_title($title.as_str());
        $this.unit_name_prefix_title.replace($title);
    };
}

#[macro_export]
macro_rules! common_methods {
    ($struct_name:ident) => {
        impl $struct_name {
            pub(super) fn validate_entry_changed(&self) {
                self.validate_unit_name(true);
            }

            fn validate_unit_name(&self, entry_changed: bool) -> bool {
                let window = upgrade_opt!(self.window.get(), false);
                window.validate_unit_name(
                    &self.unit_name_prefix_entry,
                    entry_changed,
                    &self.fix_name_button,
                    &self.unit_name_prefix_title.borrow(),
                )
            }

            pub(crate) fn prefix(&self) -> glib::GString {
                self.unit_name_prefix_entry.text()
            }

            fn set_dbus_level(&self, level: UnitDBusLevel) {
                let selected_idx = self.dbus_level_combo.selected();

                if let Some(model) = self.dbus_level_combo.model() {
                    for position in 0..model.n_items() {
                        if let Some(item) =
                            model.item(position).and_downcast_ref::<$crate::widget::creator::dbus_level::DBusLevelSelect>()
                            && item.key() == level.as_str()
                        {
                            if position != selected_idx {
                                self.dbus_level_combo.set_selected(position);
                            } else {
                                break;
                            }
                        }
                    }
                }
            }

            fn validate_unit_wanted_by(&self) {
                common::validate_unit_common(
                    &self.wanted_by_entry.get(),
                    "WantedBy",
                    Some(&self.wanted_by_entry.text()),
                    self.window(),
                );
            }

            fn window(&self) -> Option<UnitCreatorWindow> {
                self.window.get().and_then(|w| w.upgrade())
            }
        }

    };
}

#[macro_export]
macro_rules! common_methods_mod {
    ($struct_name:ident) => {
        impl $struct_name {
            pub fn update_from_file_content(&self, content: &str) {
                self.imp().update_from_file_content(content);
            }

            pub fn file_content(&self) -> String {
                self.imp().file_content()
            }

            pub fn validate(&self) -> bool {
                self.imp().validate()
            }

            pub fn advanced_mode(&self, advanced: bool) {
                self.imp().advanced_mode(advanced);
            }

            pub fn set_level(&self, level: base::enums::UnitDBusLevel) {
                self.imp().set_level(level);
            }

            pub fn set_window(&self, window: WeakRef<UnitCreatorWindow>) {
                self.imp().set_window(window);
            }

            pub fn prefix(&self) -> glib::GString {
                self.imp().prefix()
            }
        }
    };
}

pub fn validate_unit_common(
    preference: &(impl IsA<adw::PreferencesRow> + gtk::prelude::WidgetExt),
    prefix: &str,
    unit_name: Option<&str>,
    window: Option<UnitCreatorWindow>,
) {
    let unit_name = unit_name.map(|s| s.trim()).unwrap_or_default();
    let name_err = if unit_name.is_empty() {
        CreateUnitErr::NoErr
    } else {
        match is_fill_exist(window, unit_name) {
            Ok(true) => CreateUnitErr::NoErr,
            Ok(false) => CreateUnitErr::NotUnit,
            Err(e) => e,
        }
    };

    CreateUnitErr::apply_validation_result(preference, &name_err, prefix);
}

pub(crate) fn is_fill_exist(
    window: Option<UnitCreatorWindow>,
    unit_name: &str,
) -> Result<bool, CreateUnitErr> {
    let Some(window) = window else {
        error!("No parent window");
        return Err(CreateUnitErr::Unknown);
    };

    Ok(window.unit_names()?.contains(unit_name))
}

pub fn set_initial_folder(file_dialog: &gtk::FileDialog) {
    if let Ok(home) = std::env::var("HOME") {
        let path = Path::new(&home);
        let dir = gio::File::for_path(path);
        file_dialog.set_initial_folder(Some(&dir));
    }
}

pub fn get_file_path_in_quotes(text: &str) -> &str {
    let text = text.trim_start();
    let mut begin = 0;
    let mut end = text.len();
    let mut in_quotes = false;

    for (idx, char) in text.char_indices() {
        if char.is_whitespace() && !in_quotes {
            end = idx;
            break;
        } else if char == '"' {
            if idx == 0 {
                in_quotes = true;
                begin = 1;
            } else {
                end = idx;
                break;
            }
        }
    }

    &text[begin..end]
}

pub(crate) fn fix_file_exists(
    unit_prefix: &str,
    creation_type: UnitCreateType,
    unit_names: &BTreeSet<String>,
) -> Option<String> {
    if !contains_prefix(unit_prefix, creation_type, unit_names) {
        return None;
    }

    let regex = Regex::new(r"\d+$").expect("Valid regex");

    let (prefix, mut end_num) = if let Some(cap) = regex.captures(unit_prefix)
        && let Some(matchr) = cap.get(0)
    {
        let num = &unit_prefix[matchr.start()..];
        let Ok(end_num) = num
            .parse::<isize>()
            .inspect_err(|e| warn!("Parse error {:?}", e))
        else {
            return None;
        };
        (&unit_prefix[..matchr.start()], end_num)
    } else {
        (unit_prefix, 1)
    };

    loop {
        let new_prefix = format!("{}{}", prefix, end_num);
        debug!(
            "New unit name prefix {:?} for {:?}",
            new_prefix, creation_type
        );
        if !contains_prefix(&new_prefix, creation_type, unit_names) {
            return Some(new_prefix);
        }
        end_num += 1;
    }
}

pub(crate) fn contains_prefix(
    unit_prefix: &str,
    creation_type: UnitCreateType,
    unit_names: &BTreeSet<String>,
) -> bool {
    match creation_type {
        UnitCreateType::ServiceTimer => {
            unit_names.contains(&UnitCreateType::Service.full_name(unit_prefix))
                || unit_names.contains(&UnitCreateType::Timer.full_name(unit_prefix))
        }
        create_type => unit_names.contains(&create_type.full_name(unit_prefix)),
    }
}

pub(crate) fn fix_wrong_characters(unit_prefix: &str) -> Cow<'_, str> {
    let re = regex::Regex::new(super::INVALID_UNIT_CHAR).unwrap();
    re.replace_all(unit_prefix, "_")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::creator::VALID_UNIT_NAME;
    use test_base::init_logs;

    #[test]
    fn test_get_file_path() {
        init_logs();
        assert_eq!(get_file_path_in_quotes("text"), "text");
        assert_eq!(get_file_path_in_quotes("  text"), "text");
        assert_eq!(get_file_path_in_quotes("  text   "), "text");
        assert_eq!(get_file_path_in_quotes("  text -f  "), "text");
        assert_eq!(get_file_path_in_quotes(r#""text asdf" xxx"#), "text asdf");
        assert_eq!(get_file_path_in_quotes("\"\"text"), "");
        assert_eq!(get_file_path_in_quotes(" \"file path\" -1"), "file path");
        //Linux can have tailing spaces
        assert_eq!(
            get_file_path_in_quotes("       \"   file path \" -1"),
            "   file path "
        );

        assert_eq!(
            get_file_path_in_quotes("/home/plr/bin/AppDir/etc"),
            "/home/plr/bin/AppDir/etc"
        );
    }

    #[test]
    fn test_unit_name_regex() {
        let re = regex::Regex::new(VALID_UNIT_NAME).unwrap();

        // Valid cases: alphanumeric, underscore, hyphen
        assert!(re.is_match("service1"));
        assert!(re.is_match("my-service"));
        assert!(re.is_match("unit_name"));
        assert!(re.is_match("unit_name@"));
        assert!(re.is_match("Unit123"));
        assert!(re.is_match("a"));
        assert!(re.is_match("1"));
        assert!(re.is_match("_"));
        assert!(re.is_match("-"));
        assert!(re.is_match("org.freedesktop.network1"));
        assert!(re.is_match(r"org\freedesktop\network1"));
        assert!(re.is_match(r"org:freedesktop:network1"));

        // Invalid cases: spaces, special characters, empty string
        assert!(!re.is_match("service with space"));
        assert!(!re.is_match("service@domain"));
        assert!(!re.is_match(""));
        assert!(!re.is_match("service/"));
        assert!(!re.is_match("service name"));
        assert!(!re.is_match("service\tname"));
        assert!(!re.is_match(" service_name"));
        assert!(!re.is_match("service_name "));
    }

    #[test]
    fn fix_wrong_characters_replaces_invalid_characters() {
        assert_eq!(fix_wrong_characters("my unit/@name"), "my_unit__name");
        assert_eq!(
            fix_wrong_characters(r"my.service_name\unit:foo-2"),
            r"my.service_name\unit:foo-2"
        );
    }

    #[test]
    fn test_fix_file_exists_case() {
        let unit_names = BTreeSet::from([
            "worker9.service".to_owned(),
            "worker10.service".to_owned(),
            "worker.service".to_owned(),
            "worker1.service".to_owned(),
            "worker2.service".to_owned(),
            "worker3.timer".to_owned(),
        ]);

        //No needd to fix
        assert_eq!(
            fix_file_exists("worker8", UnitCreateType::Service, &unit_names).as_deref(),
            None
        );

        assert_eq!(
            fix_file_exists("worker9", UnitCreateType::Service, &unit_names).as_deref(),
            Some("worker11")
        );

        assert_eq!(
            fix_file_exists("worker", UnitCreateType::ServiceTimer, &unit_names).as_deref(),
            Some("worker4")
        );

        //No needd to fix
        assert_eq!(
            fix_file_exists("pizza", UnitCreateType::ServiceTimer, &unit_names).as_deref(),
            None
        );
    }
}
