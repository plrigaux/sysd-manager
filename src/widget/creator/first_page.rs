use crate::widget::creator::{PageType, UnitCreateType, UnitCreatorWindow};
use adw::prelude::NavigationPageExt;
use glib::{WeakRef, subclass::types::ObjectSubclassIsExt};
use gtk::{
    glib::{self},
    prelude::EditableExt,
};

glib::wrapper! {
    pub struct UnitCreatorFirstPage(ObjectSubclass<imp::UnitCreatorFirstPageImp>)
    @extends adw::NavigationPage,  gtk::Widget,
    @implements gtk::Accessible,  gtk::Buildable,  gtk::ConstraintTarget ;
}

impl UnitCreatorFirstPage {
    pub fn new(page: PageType) -> Self {
        let obj: UnitCreatorFirstPage = glib::Object::new();
        obj.set_tag(Some(page.id()));
        obj
    }

    pub fn fetch_settings(&self) -> (bool, String) {
        let runtime = self.imp().runtime_switch.state();
        let prefix = self.imp().unit_name_prefix_entry.text().trim().to_owned();
        (runtime, prefix)
    }

    pub fn validate(&self) -> bool {
        self.imp().validate()
    }

    pub fn validate_entry_changed(&self) {
        self.imp().validate_entry_changed()
    }

    pub fn set_creation_unit_type(&self, unit_type: UnitCreateType) {
        self.imp().set_creation_unit_type(unit_type);
    }

    pub(crate) fn update_unit_prefix(&self, escaped_prefix: String) -> super::CreateUnitErr {
        self.imp().update_unit_prefix(escaped_prefix)
    }

    pub fn set_window(&self, window: WeakRef<UnitCreatorWindow>) {
        self.imp().set_window(window);
    }
}

mod imp {

    use super::*;
    use crate::{
        systemd_gui::new_settings,
        upgrade, upgrade_opt,
        widget::{
            self,
            creator::{
                ACTION_CREATOR_UNIT_BUS, CreateUnitErr, INVALID_UNIT_CHAR, UnitCreateType,
                UnitCreatorWindow, VALID_UNIT_NAME,
            },
        },
    };
    use adw::{prelude::*, subclass::prelude::*};
    use base::enums::UnitDBusLevel;
    use gettextrs::pgettext;
    use glib::WeakRef;
    use gtk::glib;
    use regex::Regex;
    use std::{
        borrow::Cow,
        cell::{OnceCell, RefCell},
        collections::BTreeSet,
    };
    use tracing::{debug, error, info, warn};

    const CREATE_UNIT_RUNTIME: &str = "create-unit-runtime";

    #[derive(Default, gtk::CompositeTemplate, glib::Properties, Debug)]
    #[template(resource = "/io/github/plrigaux/sysd-manager/create_first.ui")]
    #[properties(wrapper_type = super::UnitCreatorFirstPage)]
    pub struct UnitCreatorFirstPageImp {
        #[template_child]
        pub(super) unit_name_prefix_entry: TemplateChild<adw::EntryRow>,

        #[template_child]
        fix_name_button: TemplateChild<gtk::Button>,

        #[template_child]
        pub(super) runtime_switch: TemplateChild<gtk::Switch>,

        re: OnceCell<Regex>,

        pub(super) window: OnceCell<WeakRef<UnitCreatorWindow>>,

        unit_prefix_name: RefCell<String>,
    }

    impl UnitCreatorFirstPageImp {
        pub(super) fn validate_entry_changed(&self) {
            self.validate_unit_name(true);
        }

        fn validate_entry(&self) -> bool {
            self.validate_unit_name(false)
        }

        fn validate_unit_name(&self, entry_changed: bool) -> bool {
            let entry = self.unit_name_prefix_entry.get();
            let text = entry.text();
            let text = text.trim();

            let name_err = self.global_validation(text, entry_changed);
            let prefix = self.unit_prefix_name.borrow();
            let fix_visible = matches!(
                name_err,
                CreateUnitErr::FileExits | CreateUnitErr::WrongChar
            );
            self.fix_name_button.set_visible(fix_visible);
            CreateUnitErr::apply_validation_result_error(&entry, &name_err, &prefix, true)
        }

        fn global_validation(&self, text: &str, entry_changed: bool) -> CreateUnitErr {
            const MAX: usize = 255;

            if text.is_empty() {
                if entry_changed {
                    CreateUnitErr::NoErr
                } else {
                    CreateUnitErr::Empty
                }
            } else {
                let window = upgrade_opt!(self.window.get(), CreateUnitErr::Unknown);
                if window.creation_type().max_suffix_len() + text.len() > MAX {
                    CreateUnitErr::TooLong(MAX)
                } else if !self.unit_name_validator().is_match(text) {
                    CreateUnitErr::WrongChar
                } else if self.is_fill_exist(text) {
                    CreateUnitErr::FileExits
                } else {
                    CreateUnitErr::NoErr
                }
            }
        }

        pub(super) fn set_creation_unit_type(&self, unit_type: UnitCreateType) {
            //Entry title for unit name prefix
            let mut title = pgettext("creator", "Unit Name Prefix");
            match unit_type {
                UnitCreateType::Mount => {
                    //Entry title for unit name prefix
                    let suffix_title = pgettext("creator", "(automatically generated )");
                    title.push(' ');
                    title.push_str(&suffix_title);
                    self.unit_prefix_name.replace(title);
                    self.unit_name_prefix_entry.set_sensitive(false);
                }
                _ => {
                    self.unit_prefix_name.replace(title);
                    self.unit_name_prefix_entry.set_sensitive(true);
                }
            }

            let title = self.unit_prefix_name.borrow();
            self.unit_name_prefix_entry.set_title(&title);
        }

        fn unit_name_validator(&self) -> &Regex {
            self.re
                .get_or_init(|| regex::Regex::new(VALID_UNIT_NAME).unwrap())
        }

        pub(crate) fn validate(&self) -> bool {
            self.validate_entry()
        }

        pub(super) fn set_window(&self, window: WeakRef<UnitCreatorWindow>) {
            let _ = self.window.set(window.clone());

            let window = upgrade!(window);
            // window.set_creation_type(UnitCreateType::Service);
            // window.insert_page(&UnitCreateType::Service);
            {
                let creator_window = self.obj().downgrade();
                self.unit_name_prefix_entry.connect_changed(move |_| {
                    upgrade!(creator_window).imp().validate_entry_changed();
                });
            }

            let settings = new_settings();

            let creation_unit_bus = settings.create_action(&ACTION_CREATOR_UNIT_BUS[8..]);
            let first_page = self.downgrade();
            let creation_window = window.downgrade();
            creation_unit_bus.connect_state_notify(move |action| {
                let Some(state) = action.state().and_then(|state_v| state_v.get::<String>()) else {
                    warn!("No state");
                    return;
                };

                // let creation_window = creation_window.clone();
                let creation_window = upgrade!(creation_window);
                let first_page = upgrade!(first_page);
                let level: UnitDBusLevel = state.into();
                first_page.set_level(creation_window, level);
                glib::spawn_future_local(async move {
                    first_page.validate_entry_changed();
                });
            });

            let unit_bus = settings.string(&ACTION_CREATOR_UNIT_BUS[8..]);

            let level: UnitDBusLevel = unit_bus.into();
            window.set_level(level);

            let jailbreak: gio::ActionEntry<_> = gio::ActionEntry::builder("jailbreak-how-to")
                .activate(|_, _, _| {
                    let launcher = gtk::UriLauncher::new(
                        "https://github.com/plrigaux/sysd-manager/wiki/Flatpak",
                    );
                    launcher.launch(
                        None::<&gtk::Window>,
                        None::<&gio::Cancellable>,
                        move |result| {
                            if let Err(error) = result {
                                warn!("Finished launch Error {error:?}")
                            }
                        },
                    );
                })
                .build();

            let action_group = window.imp().action_group.borrow().clone();
            action_group.add_action_entries([jailbreak]);
            action_group.add_action(&creation_unit_bus);
            window.insert_action_group("creator", Some(&action_group));

            let bus_level = settings.string(&ACTION_CREATOR_UNIT_BUS[8..]);
            self.set_level(window, bus_level.into());
        }

        fn set_level(&self, creation_window: UnitCreatorWindow, level: UnitDBusLevel) {
            creation_window.set_level(level);
        }

        fn is_fill_exist(&self, unit_prefix: &str) -> bool {
            let Some(window) = self.window.get().and_then(|w| w.upgrade()) else {
                error!("No parent window");
                return false;
            };

            let Ok(unit_names) = window.unit_names() else {
                error!("No unit names");
                return false;
            };

            let creation_type = window.creation_type();
            contains_prefix(unit_prefix, creation_type, &unit_names)
        }

        pub(super) fn update_unit_prefix(&self, escaped_prefix: String) -> CreateUnitErr {
            self.unit_name_prefix_entry.set_text(&escaped_prefix);
            self.global_validation(&escaped_prefix, false)
        }

        fn fix_unit_name(&self) {
            info!("Fixing unit name");

            let entry = self.unit_name_prefix_entry.get();
            let text = entry.text();
            let unit_prefix = text.trim();

            match self.global_validation(unit_prefix, true) {
                CreateUnitErr::FileExits => {
                    let Some(window) = self.window.get().and_then(|w| w.upgrade()) else {
                        error!("No parent window");
                        return;
                    };

                    let Some(unit_names) = window.unit_names().ok() else {
                        error!("No parent window");
                        return;
                    };

                    let creation_type = window.creation_type();
                    if let Some(new_prefix) =
                        fix_file_exists(unit_prefix, creation_type, &unit_names)
                    {
                        entry.set_text(&new_prefix);
                    }
                }
                CreateUnitErr::WrongChar => {
                    let replaced_prefix = fix_wrong_characters(unit_prefix);
                    entry.set_text(&replaced_prefix);
                }
                err => {
                    warn!("Can't fix {:?}", err)
                }
            }
        }
    }

    fn fix_file_exists(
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

    fn fix_wrong_characters(unit_prefix: &str) -> Cow<'_, str> {
        let re = regex::Regex::new(INVALID_UNIT_CHAR).unwrap();
        re.replace_all(unit_prefix, "_")
    }

    fn contains_prefix(
        unit_prefix: &str,
        creation_type: UnitCreateType,
        unit_names: &BTreeSet<String>,
    ) -> bool {
        match creation_type {
            UnitCreateType::TimerService => {
                unit_names.contains(&UnitCreateType::Service.full_name(unit_prefix))
                    || unit_names.contains(&UnitCreateType::Timer.full_name(unit_prefix))
            }
            create_type => unit_names.contains(&create_type.full_name(unit_prefix)),
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for UnitCreatorFirstPageImp {
        const NAME: &'static str = "UnitFileCreatorFirstPage";
        type Type = UnitCreatorFirstPage;
        type ParentType = adw::NavigationPage;

        fn class_init(klass: &mut Self::Class) {
            // The layout manager determines how child widgets are laid out.
            klass.bind_template();
            // klass.bind_template_callbacks();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    #[glib::derived_properties]
    impl ObjectImpl for UnitCreatorFirstPageImp {
        fn constructed(&self) {
            self.parent_constructed();

            let event_focus = gtk::EventControllerFocus::new();
            let this = self.downgrade();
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

            self.unit_name_prefix_entry.add_controller(event_focus);

            let event_controller = widget::clear_on_escape();
            self.unit_name_prefix_entry.add_controller(event_controller);

            let settings = new_settings();
            settings
                .bind(CREATE_UNIT_RUNTIME, &self.runtime_switch.get(), "active")
                .build();

            let this = self.downgrade();
            self.fix_name_button.connect_clicked(move |_b| {
                let this = upgrade!(this);
                this.fix_unit_name()
            });
        }
    }

    impl UnitCreatorFirstPageImp {}

    impl WidgetImpl for UnitCreatorFirstPageImp {}

    impl NavigationPageImpl for UnitCreatorFirstPageImp {}

    #[cfg(test)]
    mod tests {
        use super::{fix_file_exists, fix_wrong_characters};
        use crate::widget::creator::UnitCreateType;
        use std::collections::BTreeSet;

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
                fix_file_exists("worker", UnitCreateType::TimerService, &unit_names).as_deref(),
                Some("worker4")
            );

            //No needd to fix
            assert_eq!(
                fix_file_exists("pizza", UnitCreateType::TimerService, &unit_names).as_deref(),
                None
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::widget::creator::VALID_UNIT_NAME;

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
}
