use crate::widget::creator::{PageType, UnitCreateType, UnitCreatorWindow};
use adw::prelude::NavigationPageExt;
use base::enums::UnitDBusLevel;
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
    pub fn new() -> Self {
        let obj: UnitCreatorFirstPage = glib::Object::new();
        obj.set_tag(Some(PageType::Start.id()));
        obj
    }

    // pub fn fetch_settings(&self) -> (bool, String) {
    //     let runtime = self.imp().runtime_switch.state();
    //     let prefix = self.imp().unit_name_prefix_entry.text().trim().to_owned();
    //     (runtime, prefix)
    // }

    pub fn validate(&self) -> bool {
        self.imp().validate()
    }

    // pub fn validate_entry_changed(&self) {
    //     self.imp().validate_entry_changed()
    // }

    pub fn set_creation_unit_type(&self, unit_type: UnitCreateType) {
        self.imp().set_creation_unit_type(unit_type);
    }

    pub(crate) fn update_unit_prefix(&self, escaped_prefix: String) -> super::CreateUnitErr {
        self.imp().update_unit_prefix(escaped_prefix)
    }

    pub fn set_window(&self, window: WeakRef<UnitCreatorWindow>) {
        self.imp().set_window(window);
    }

    pub fn set_level(&self, level: UnitDBusLevel) {
        self.imp().set_level(level);
    }
}

mod imp {

    use super::*;
    use crate::{
        upgrade, upgrade_opt,
        widget::{
            self,
            creator::{CreateUnitErr, UnitCreateType, UnitCreatorWindow, VALID_UNIT_NAME},
        },
    };
    use adw::{prelude::*, subclass::prelude::*};
    use base::enums::UnitDBusLevel;
    use gettextrs::pgettext;
    use glib::WeakRef;
    use gtk::glib;
    use regex::Regex;
    use std::{
        cell::{OnceCell, RefCell},
        collections::BTreeSet,
    };
    use tracing::{error, warn};

    #[derive(Default, gtk::CompositeTemplate, glib::Properties, Debug)]
    #[template(resource = "/io/github/plrigaux/sysd-manager/create_first.ui")]
    #[properties(wrapper_type = super::UnitCreatorFirstPage)]
    pub struct UnitCreatorFirstPageImp {
        #[template_child]
        pub(super) unit_name_prefix_entry: TemplateChild<adw::EntryRow>,

        re: OnceCell<Regex>,

        pub(super) window: OnceCell<WeakRef<UnitCreatorWindow>>,

        unit_prefix_name: RefCell<String>,
    }

    impl UnitCreatorFirstPageImp {
        // fn validate_unit_name(&self, entry_changed: bool) -> bool {
        //     let entry = self.unit_name_prefix_entry.get();
        //     let text = entry.text();
        //     let text = text.trim();

        //     let name_err = self.global_validation(text, entry_changed);
        //     let prefix = self.unit_prefix_name.borrow();
        //     let fix_visible = matches!(
        //         name_err,
        //         CreateUnitErr::FileExits | CreateUnitErr::WrongChar
        //     );
        //     CreateUnitErr::apply_validation_result_error(&entry, &name_err, &prefix, true)
        // }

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
            true
        }

        pub(super) fn set_window(&self, window: WeakRef<UnitCreatorWindow>) {
            let _ = self.window.set(window.clone());

            let window = upgrade!(window);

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
            window.insert_action_group("creator", Some(&action_group));
        }

        pub(super) fn set_level(&self, _level: UnitDBusLevel) {
            // let this = self.downgrade();
            // glib::spawn_future_local(async move {
            //     let this = upgrade!(this);
            //     this.validate_entry_changed();
            // });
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
    }

    fn contains_prefix(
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
        }
    }

    impl UnitCreatorFirstPageImp {}

    impl WidgetImpl for UnitCreatorFirstPageImp {}

    impl NavigationPageImpl for UnitCreatorFirstPageImp {}
}
