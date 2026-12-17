use super::*;
use crate::{
    common_methods, unit_name_prefix_construct, upgrade, upgrade_opt,
    widget::creator::{
        CreateUnitErr, UnitCreateType,
        common::{self},
        creator_page_service::standard_output::{StandardOutput, output_file_descriptor},
        mydropdown::MyDropDown,
        suggestion::SuggestionRow,
        unit_file::{STANDARD_ERROR, STANDARD_OUTPUT, UnitFileData},
    },
};
use adw::{prelude::*, subclass::prelude::*};
use gettextrs::pgettext;
use gtk::glib;
use indexmap::{IndexMap, map::Entry};
use itertools::{EitherOrBoth, Itertools};
use regex::Regex;
use std::{
    cell::{Cell, OnceCell, RefCell},
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
};
use tracing::{debug, warn};

const VALIDATE_CPU_QUOTA_REGEX: &str = r"\d+%";
const VALIDATE_MEMORY_HIGH_REGEX: &str = r"^[1-9][0-9]*[%KMGT]?$";

#[derive(Default, gtk::CompositeTemplate, glib::Properties)]
#[template(resource = "/io/github/plrigaux/sysd-manager/creator_page_service.ui")]
#[properties(wrapper_type = super::CreatorPageService)]
pub struct CreatorPageServiceImp {
    #[property(get, set, default)]
    creation_type: Cell<UnitCreateType>,

    #[template_child]
    description_entry: TemplateChild<adw::EntryRow>,

    #[template_child]
    exec_start_entry: TemplateChild<adw::EntryRow>,

    #[template_child]
    exec_reload_entry: TemplateChild<adw::EntryRow>,

    #[template_child]
    environment_entry: TemplateChild<adw::EntryRow>,

    #[template_child]
    working_directory_entry: TemplateChild<adw::EntryRow>,

    #[template_child]
    restart_policy_combo: TemplateChild<MyDropDown>,

    #[template_child]
    unit_wants: TemplateChild<MyDropDown>,

    #[template_child]
    unit_after: TemplateChild<MyDropDown>,

    #[template_child]
    service_group: TemplateChild<adw::PreferencesGroup>,

    #[template_child]
    memory_high_entry: TemplateChild<adw::EntryRow>,

    #[template_child]
    cpu_quota_entry: TemplateChild<adw::EntryRow>,

    #[template_child]
    user_combo: TemplateChild<MyDropDown>,

    #[template_child]
    group_combo: TemplateChild<MyDropDown>,

    #[template_child]
    standard_output_entry: TemplateChild<SuggestionRow>,

    #[template_child]
    standard_error_entry: TemplateChild<SuggestionRow>,

    #[template_child]
    resource_control_group: TemplateChild<adw::PreferencesGroup>,

    #[template_child]
    wanted_by_entry: TemplateChild<SuggestionRow>,

    #[template_child]
    unit_name_prefix_entry: TemplateChild<adw::EntryRow>,

    #[template_child]
    fix_name_button: TemplateChild<gtk::Button>,

    #[template_child]
    dbus_level_combo: TemplateChild<adw::ComboRow>,

    #[template_child]
    install_group: TemplateChild<adw::PreferencesGroup>,

    pub window: OnceCell<WeakRef<UnitCreatorWindow>>,

    pub(super) file_data: RefCell<UnitFileData>,

    pub(super) widget_track: RefCell<IndexMap<String, Vec<gtk::Widget>>>,

    validate_cpu_quota_regex: OnceCell<Regex>,
    validate_memory_high_regex: OnceCell<Regex>,
    unit_name_prefix_title: RefCell<String>,
}

#[glib::object_subclass]
impl ObjectSubclass for CreatorPageServiceImp {
    const NAME: &'static str = "CreatorPageService";
    type Type = CreatorPageService;
    type ParentType = adw::NavigationPage;

    fn class_init(klass: &mut Self::Class) {
        // The layout manager determines how child widgets are laid out.
        SuggestionRow::default();
        klass.bind_template();
        klass.bind_template_callbacks();
    }

    fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
        obj.init_template();
    }
}

#[glib::derived_properties]
impl ObjectImpl for CreatorPageServiceImp {
    fn constructed(&self) {
        self.parent_constructed();

        let event_focus = gtk::EventControllerFocus::new();
        event_focus.connect_enter(|event| {
            if let Some(entry) = event.widget().and_downcast_ref::<adw::EntryRow>() {
                entry.select_region(0, -1);
            }
        });

        let this = self.downgrade();
        event_focus.connect_leave(move |event| {
            if let Some(entry) = event.widget().and_downcast_ref::<adw::EntryRow>()
                && CreatorPageServiceImp::validate_entry_exec_start(entry, false)
            {
                let text = entry.text();
                let this = upgrade!(this);
                if !text.is_empty()
                    && this.unit_name_prefix_entry.text().is_empty()
                    && let Some((_, prog)) = text.rsplit_once('/')
                {
                    let exec = if let Some((clean_exec, _)) =
                        prog.split_once(|c| char::is_ascii_whitespace(&c))
                    {
                        clean_exec
                    } else {
                        prog
                    };

                    this.unit_name_prefix_entry.set_text(exec);
                }
            }
        });

        self.exec_start_entry.add_controller(event_focus);

        self.exec_start_entry.connect_changed(move |entry| {
            CreatorPageServiceImp::validate_entry_exec_start(entry, true);
        });

        let event_focus = gtk::EventControllerFocus::new();
        event_focus.connect_enter(|event| {
            if let Some(entry) = event.widget().and_downcast_ref::<adw::EntryRow>() {
                entry.select_region(0, -1);
            }
        });
        event_focus.connect_leave(|event| {
            if let Some(entry) = event.widget().and_downcast_ref::<adw::EntryRow>() {
                CreatorPageServiceImp::validate_entry_exec_reload(entry, false);
            }
        });
        self.exec_reload_entry.add_controller(event_focus);
        self.exec_reload_entry.connect_changed(|entry| {
            CreatorPageServiceImp::validate_entry_exec_reload(entry, true);
        });

        let vec = vec![
            "always",
            "on-success",
            "on-failure",
            "on-abnormal",
            "on-abort",
            "on-watchdog",
        ];

        let model = gtk::StringList::new(&vec);

        self.restart_policy_combo.set_model(Some(&model));

        self.description_entry
            .connect_has_focus_notify(|entry| entry.select_region(0, -1));
        self.description_entry
            .connect_focus_on_click_notify(|entry| entry.select_region(0, -1));
        self.exec_reload_entry
            .connect_focus_on_click_notify(|entry| entry.select_region(0, -1));
        self.working_directory_entry
            .connect_has_focus_notify(|entry| entry.select_region(0, -1));
        self.working_directory_entry
            .connect_focus_on_click_notify(|entry| entry.select_region(0, -1));

        self.add_track(ENVIRONMENT, &self.environment_entry.get());

        let users = unsafe { uzers::all_users() };

        let mut users: Vec<_> = users
            .map(|u| u.name().to_string_lossy().into_owned())
            .collect();

        users.sort();

        let model = gtk::StringList::new(&[]);
        for user in users {
            model.append(&user);
        }
        self.user_combo.set_model(Some(&model));

        let groups = unsafe { uzers::all_groups() };

        let mut groups: Vec<_> = groups
            .map(|u| u.name().to_string_lossy().into_owned())
            .collect();

        groups.sort();

        let model = gtk::StringList::new(&[]);
        for group in groups {
            model.append(&group);
        }
        self.group_combo.set_model(Some(&model));

        let this = self.downgrade();
        let event_focus = gtk::EventControllerFocus::new();
        event_focus.connect_leave(move |_| {
            let this = upgrade!(this);
            this.validate_cpu_quota();
        });

        self.cpu_quota_entry.add_controller(event_focus);

        let event_focus = gtk::EventControllerFocus::new();
        let this = self.downgrade();
        event_focus.connect_leave(move |_| {
            let this = upgrade!(this);
            this.validate_memory_high();
        });

        self.memory_high_entry.add_controller(event_focus);

        let event_focus = gtk::EventControllerFocus::new();
        event_focus.connect_leave(move |event| {
            if let Some(entry) = event.widget().and_downcast_ref::<adw::EntryRow>() {
                CreatorPageServiceImp::validate_working_directory(entry);
            }
        });

        self.working_directory_entry.add_controller(event_focus);

        let model = standard_output::outputs();
        self.standard_output_entry.set_model(Some(&model));
        self.standard_error_entry.set_model(Some(&model));

        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(move |_factory, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let row = gtk::Label::builder().xalign(0.0).use_markup(true).build();
            item.set_child(Some(&row));
        });

        factory.connect_bind(move |_factory, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let data = item
                .item()
                .and_downcast::<standard_output::StandardOutput>()
                .unwrap();

            let child = item.child().and_downcast::<gtk::Label>().unwrap();

            child.set_label(&data.label());
        });

        self.standard_output_entry.set_factory(Some(&factory));
        self.standard_error_entry.set_factory(Some(&factory));

        let expression = gtk::PropertyExpression::new(
            StandardOutput::static_type(),
            None::<gtk::Expression>,
            "text",
        );

        self.standard_output_entry
            .set_expression(expression.clone());
        self.standard_error_entry.set_expression(expression);

        let event_focus = gtk::EventControllerFocus::new();
        let this = self.obj().clone();
        event_focus.connect_leave(move |event| {
            if let Some(entry) = event.widget().and_downcast_ref::<adw::EntryRow>() {
                CreatorPageServiceImp::validate_standard_output_and_error(
                    this.imp(),
                    entry,
                    STANDARD_OUTPUT,
                );
            }
        });

        self.standard_output_entry.add_controller(event_focus); //Can't clone controller
        let event_focus = gtk::EventControllerFocus::new();
        let this = self.obj().clone();
        event_focus.connect_leave(move |event| {
            if let Some(entry) = event.widget().and_downcast_ref::<adw::EntryRow>() {
                CreatorPageServiceImp::validate_standard_output_and_error(
                    this.imp(),
                    entry,
                    STANDARD_ERROR,
                );
            }
        });
        self.standard_error_entry.add_controller(event_focus);

        self.wanted_by_entry.set_popup_width(400);
        let event_controller = gtk::EventControllerFocus::new();
        let this = self.downgrade();
        event_controller.connect_leave(move |_event| {
            let this = upgrade!(this);
            this.validate_unit_wanted_by();
        });
        self.wanted_by_entry.add_controller(event_controller);

        //Entry title for unit name prefix
        let title = pgettext("creator", "Service Name Prefix");
        unit_name_prefix_construct!(self, title, UnitCreateType::Service);

        self.obj().connect_shown(move |service_page| {
            service_page.imp().exec_start_entry.grab_focus();
        });
    }
}

impl CreatorPageServiceImp {
    pub(super) fn set_window(&self, window: WeakRef<UnitCreatorWindow>) {
        let _ = self.window.set(window);
    }

    pub(super) fn validate(&self) -> bool {
        let mut valid = self.validate_exec_start();
        valid &= self.validate_unit_name(false);
        Self::validate_entry_exec_reload(&self.exec_reload_entry, false);
        Self::validate_working_directory(&self.working_directory_entry);
        self.validate_memory_high();
        self.validate_cpu_quota();
        self.validate_standard_output_and_error(&self.standard_output_entry.get(), STANDARD_OUTPUT);
        self.validate_standard_output_and_error(&self.standard_error_entry.get(), STANDARD_ERROR);
        self.validate_unit_wanted_by();
        self.validate_unit_wants();
        self.validate_unit_after();
        valid
    }

    fn validate_exec_start(&self) -> bool {
        Self::validate_entry_exec_start(&self.exec_start_entry, false)
    }

    fn validate_entry_exec_start(entry: &adw::EntryRow, typing_change: bool) -> bool {
        let text = entry.text();
        let text_trimed = text.trim();
        if text.as_str() != text_trimed {
            entry.set_text(text_trimed);
        }

        let name_err = if text_trimed.is_empty() {
            if typing_change {
                CreateUnitErr::NoErr
            } else {
                CreateUnitErr::Mandatory
            }
        } else {
            Self::validate_exec(text_trimed)
        };

        let is_error = matches!(name_err, CreateUnitErr::Mandatory);
        CreateUnitErr::apply_validation_result_error(entry, &name_err, "ExecStart", is_error);
        !is_error
    }

    fn validate_entry_exec_reload(entry: &adw::EntryRow, _typing_change: bool) -> bool {
        let text = entry.text();
        let text_trimed = text.trim();
        if text.as_str() != text_trimed {
            entry.set_text(text_trimed);
        }

        let name_err = if text_trimed.is_empty() {
            CreateUnitErr::NoErr
        } else {
            Self::validate_exec(text_trimed)
        };

        let is_error = matches!(name_err, CreateUnitErr::Mandatory);
        CreateUnitErr::apply_validation_result_error(entry, &name_err, "ExecReload", is_error);
        !is_error
    }

    fn validate_exec(text: &str) -> CreateUnitErr {
        let text_file_path = common::get_file_path_in_quotes(text);

        let path = Path::new(text_file_path);

        if !path.exists() {
            CreateUnitErr::FileNotExits
        } else if !path.is_file() {
            CreateUnitErr::NotFile
        } else if !is_executable(path) {
            CreateUnitErr::NotExecutable
        } else if !path.is_absolute() {
            CreateUnitErr::NotAbsolute
        } else {
            CreateUnitErr::NoErr
        }
    }

    fn validate_working_directory(entry: &adw::EntryRow) {
        let text = entry.text();

        let text = common::get_file_path_in_quotes(text.as_str());
        let name_err = if text.is_empty() {
            CreateUnitErr::NoErr
        } else {
            let path = Path::new(text);

            if !path.exists() {
                CreateUnitErr::FileNotExits
            } else if !path.is_dir() {
                CreateUnitErr::NotDir
            } else if !is_executable(path) {
                CreateUnitErr::NotExecutable
            } else if !path.is_absolute() {
                CreateUnitErr::NotAbsolute
            } else {
                CreateUnitErr::NoErr
            }
        };

        CreateUnitErr::apply_validation_result(entry, &name_err, "WorkingDirectory");
    }

    fn cpu_quota_regex(&self) -> &Regex {
        self.validate_cpu_quota_regex
            .get_or_init(|| Regex::new(VALIDATE_CPU_QUOTA_REGEX).unwrap())
    }

    fn validate_cpu_quota(&self) {
        let entry = self.cpu_quota_entry.get();
        let text = entry.text();
        let cpuquota = "CPUQuota";
        debug!("Validating {:?} {:?}", cpuquota, text);

        let name_err = if text.is_empty() {
            CreateUnitErr::NoErr
        } else if !self.cpu_quota_regex().is_match(text.as_str()) {
            CreateUnitErr::Malformed
        } else {
            CreateUnitErr::NoErr
        };

        CreateUnitErr::apply_validation_result(&entry, &name_err, cpuquota);
    }

    fn validate_standard_output_and_error(
        &self,
        entry: &(impl IsA<adw::PreferencesRow> + gtk::prelude::EditableExt + gtk::prelude::WidgetExt),
        attribute: &str,
    ) {
        let text = entry.text();
        let text = text.as_str();
        debug!("Validating {:?} {:?}", attribute, text);

        let name_err = if text.is_empty() {
            CreateUnitErr::NoErr
        } else {
            let mut name_err = CreateUnitErr::Malformed;
            for a in output_file_descriptor() {
                if a == text
                    && !matches!(
                        text,
                        "file:path" | "append:path" | "truncate:path" | "fd:name"
                    )
                {
                    name_err = CreateUnitErr::NoErr;
                    break;
                }
            }

            if CreateUnitErr::Malformed == name_err {
                const FILE: &str = "file:";
                const APPEND: &str = "append:";
                const TRUNCATE: &str = "truncate:";
                if let Some(path) = text.strip_prefix(FILE) {
                    name_err = Self::validate_path(path);
                } else if let Some(path) = text.strip_prefix(APPEND) {
                    name_err = Self::validate_path(path);
                } else if let Some(path) = text.strip_prefix(TRUNCATE) {
                    name_err = Self::validate_path(path);
                } else if text.starts_with("fd:") {
                    name_err = CreateUnitErr::NoErr;
                }
            }
            name_err
        };

        CreateUnitErr::apply_validation_result(entry, &name_err, attribute);
    }

    fn validate_path(path: &str) -> CreateUnitErr {
        let path = path.trim_ascii();

        if path.is_empty() {
            CreateUnitErr::NoPath
        } else {
            let path = Path::new(&path);

            if !path.exists() {
                CreateUnitErr::FileNotExits
            } else if !path.is_absolute() {
                CreateUnitErr::NotAbsolute
            } else {
                CreateUnitErr::NoErr
            }
        }
    }

    fn get_memory_high_regex(&self) -> &Regex {
        self.validate_memory_high_regex
            .get_or_init(|| Regex::new(VALIDATE_MEMORY_HIGH_REGEX).unwrap())
    }

    fn validate_memory_high(&self) {
        let entry = self.memory_high_entry.get();
        let text = entry.text();
        let cpuquota = "MemoryHigh";
        debug!("Validating {:?} {:?}", cpuquota, text);

        let name_err = if text.is_empty() {
            CreateUnitErr::NoErr
        } else if !self.get_memory_high_regex().is_match(text.as_str()) {
            CreateUnitErr::Malformed
        } else {
            CreateUnitErr::NoErr
        };

        CreateUnitErr::apply_validation_result(&entry, &name_err, cpuquota);
    }

    fn add_track(&self, param: &str, widget: &impl IsA<gtk::Widget>) {
        match self.widget_track.borrow_mut().entry(param.to_owned()) {
            Entry::Occupied(mut occupied_entry) => {
                occupied_entry.get_mut().push(widget.as_ref().clone())
            }
            Entry::Vacant(vacant_entry) => {
                vacant_entry.insert_entry(vec![widget.as_ref().clone()]);
            }
        };
    }

    fn remove_track(&self, param: &str, widget: &impl IsA<gtk::Widget>) {
        if let Some(vec) = self.widget_track.borrow_mut().get_mut(param) {
            for (index, widgettt) in vec.iter().enumerate() {
                if widgettt == widget {
                    vec.remove(index);
                    break;
                }
            }
        };
    }

    pub(crate) fn update_from_unit_info(&self) {
        let window = upgrade_opt!(self.window.get());

        let model = window.imp().get_trigger_units_model();

        self.unit_wants.set_model(Some(&model));
        self.unit_after.set_model(Some(&model));
        self.wanted_by_entry.set_model(Some(&model));
    }

    pub(super) fn advanced_mode(&self, advanced: bool) {
        self.unit_wants.set_visible(advanced);
        self.unit_after.set_visible(advanced);
        self.environment_entry.set_visible(advanced);
        self.working_directory_entry.set_visible(advanced);
        self.memory_high_entry.set_visible(advanced);
        self.cpu_quota_entry.set_visible(advanced);
        self.resource_control_group.set_visible(advanced);
        self.install_group.set_visible(advanced);
        self.exec_reload_entry.set_visible(advanced);
        self.standard_output_entry.set_visible(advanced);
        self.standard_error_entry.set_visible(advanced);
    }

    fn validate_unit_wants(&self) {
        let entry = self.unit_wants.get();
        common::validate_unit_common(&entry, "Wants", entry.subtitle().as_deref(), self.window());
    }

    fn validate_unit_after(&self) {
        let entry = self.unit_after.get();
        common::validate_unit_common(&entry, "After", entry.subtitle().as_deref(), self.window());
    }

    pub(crate) fn set_level(&self, level: UnitDBusLevel) {
        let window = upgrade_opt!(self.window.get());
        let create_type = window.creation_type();
        const DEFAULT_TARGET: &str = "default.target";
        const MULTI_USER_TARGET: &str = "multi-user.target";

        self.update_from_unit_info();

        //Set default only if no other values are present
        match self.wanted_by_entry.text().as_str() {
            DEFAULT_TARGET | MULTI_USER_TARGET | "" => {
                let default_wanted_by = match (level, create_type) {
                    (_, UnitCreateType::ServiceTimer) => "",
                    (base::enums::UnitDBusLevel::System | base::enums::UnitDBusLevel::Both, _) => {
                        MULTI_USER_TARGET
                    }
                    (base::enums::UnitDBusLevel::UserSession, _) => DEFAULT_TARGET,
                };

                self.wanted_by_entry.set_text2(default_wanted_by)
            }
            _ => {}
        }

        self.set_dbus_level(level);
    }
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };

    metadata.permissions().mode() & 0o111 != 0
}

#[gtk::template_callbacks]
impl CreatorPageServiceImp {
    #[template_callback]
    fn working_directory_search_dialog_clicked(&self, _button: gtk::Button) {
        let file_dialog = gtk::FileDialog::builder()
            //Title of the folder selection widget window
            .title(pgettext("create_unit", "Select a working directory"))
            //Button title of the folder selection widget
            .accept_label(pgettext("create_unit", "Select"))
            .build();

        let create_service_page = self.obj().clone();

        let text = self.working_directory_entry.text();
        let text = common::get_file_path_in_quotes(&text);
        if text.is_empty() {
            common::set_initial_folder(&file_dialog);
        } else {
            let path = Path::new(text);
            if path.exists() {
                let file = gio::File::for_path(path);
                file_dialog.set_initial_file(Some(&file));
            } else {
                warn!("path does not exists {text}");
                common::set_initial_folder(&file_dialog);
            }
        }

        let win = self.window.get().and_then(|w| w.upgrade());
        let win = win.and_upcast_ref::<gtk::Window>();

        file_dialog.select_folder(win, None::<&gio::Cancellable>, move |result| match result {
            Ok(file) => {
                if let Some(path) = file.path() {
                    let file_path_str = path.display().to_string();
                    create_service_page
                        .imp()
                        .working_directory_entry
                        .set_text(&file_path_str);
                }
            }
            Err(e) => warn!("Unit File Selection Error {e:?}"),
        });
    }

    #[template_callback]
    fn exec_start_dialog_clicked(&self, _button: gtk::Button) {
        self.exec_dialog_clicked(
            &self.exec_start_entry,
            CreatorPageServiceImp::validate_entry_exec_start,
        );
    }

    #[template_callback]
    fn exec_reload_dialog_clicked(&self, _button: gtk::Button) {
        self.exec_dialog_clicked(
            &self.exec_reload_entry,
            CreatorPageServiceImp::validate_entry_exec_reload,
        );
    }

    fn exec_dialog_clicked(
        &self,
        entry: &adw::EntryRow,
        validate_entry: fn(&adw::EntryRow, bool) -> bool,
    ) {
        let file_dialog = gtk::FileDialog::builder()
            //Button title of the executable selection widget
            .accept_label(pgettext("create_unit", "Select"))
            //Title of the executable selection widget window
            .title(pgettext("create_unit", "Select executable"))
            .build();

        let text = entry.text();
        let text = common::get_file_path_in_quotes(&text);
        if text.is_empty() {
            common::set_initial_folder(&file_dialog);
        } else {
            let path = Path::new(text);
            if path.exists() {
                let file = gio::File::for_path(path);
                if path.is_dir() {
                    file_dialog.set_initial_folder(Some(&file));
                } else if path.is_file() {
                    file_dialog.set_initial_file(Some(&file));
                }
            } else {
                warn!("path does not exist {}", path.display());
                common::set_initial_folder(&file_dialog);
            }
        }

        let win = self.window.get().and_then(|w| w.upgrade());
        let win = win.and_upcast_ref::<gtk::Window>();

        let entry_wr = entry.downgrade();
        file_dialog.open(win, None::<&gio::Cancellable>, move |result| match result {
            Ok(file) => {
                if let Some(path) = file.path() {
                    let mut file_path_str = path.display().to_string();
                    escape(&mut file_path_str);
                    let entry = upgrade!(entry_wr);
                    entry.set_text(&file_path_str);
                    (validate_entry)(&entry, false);
                }
            }
            Err(e) => warn!("Unit File Selection Error {e:?}"),
        });
    }

    #[template_callback]
    fn environment_add_clicked(&self, _button: gtk::Button) {
        self.add_entry(ENVIRONMENT);
    }

    fn last_of(&self, id: &str) -> Option<gtk::Widget> {
        if let Some(w_list) = self.widget_track.borrow_mut().get(id)
            && let Some(w) = w_list.last()
        {
            Some(w.clone())
        } else {
            match id {
                ENVIRONMENT => Some(self.environment_entry.get().into()),
                _ => None,
            }
        }
    }

    fn add_entry(&self, id: &str) -> adw::EntryRow {
        let entry = adw::EntryRow::builder().title(id).build();

        let mut vec = Vec::new();
        let mut env_idx = 0;

        let last_of = self.last_of(id);
        for i in 0..10_000 {
            let Some(widget) = self.service_group.row(i) else {
                break;
            };

            if Some(&widget) == last_of.as_ref() {
                env_idx = i;
            }

            vec.push(widget);
        }

        //Remove next widget for inserting the new one
        for (i, w) in vec.iter().enumerate().rev() {
            if env_idx == i as u32 {
                break;
            } else {
                self.service_group.remove(w);
            }
        }

        //Insert new
        self.service_group.add(&entry);
        self.add_track(id, &entry);

        //Add other widget
        for w in vec.iter().skip(env_idx as usize + 1) {
            self.service_group.add(w);
        }

        entry
    }
}

impl CreatorPageServiceImp {
    fn remove_entry(&self, id: &str, w: &gtk::Widget) {
        self.service_group.remove(w);
        self.remove_track(id, w);
    }

    pub(super) fn update_view(&self, page: &UnitFileCreatorPage) {
        self.fill_data();
        let data = self.file_data.borrow();
        page.update_view(&data);
    }

    pub(super) fn file_content(&self) -> String {
        self.fill_data();
        self.file_data.borrow().to_file()
    }

    fn fill_data(&self) {
        let mut file_data = self.file_data.borrow_mut();

        file_data.set_description(self.description_entry.text());

        let environments = self.widget_track.borrow().get(ENVIRONMENT).map(|v| {
            v.iter()
                .filter_map(|widget| {
                    widget
                        .downcast_ref::<adw::EntryRow>()
                        .map(|entry| entry.text())
                })
                .collect::<Vec<glib::GString>>()
        });
        file_data.set_environment(environments.as_deref());
        file_data.set_exec_start(self.exec_start_entry.text());
        file_data.set_exec_reload(self.exec_reload_entry.text());
        file_data.set_user(self.user_combo.subtitle());
        file_data.set_group(self.group_combo.subtitle());
        file_data.set_working_directory(self.working_directory_entry.text());
        file_data.set_after(self.unit_after.subtitle());
        file_data.set_wants(self.unit_wants.subtitle());
        file_data.set_cpu_quota(self.cpu_quota_entry.text());
        file_data.set_memory_high(self.memory_high_entry.text());
        file_data.set_standard_output(self.standard_output_entry.text());
        file_data.set_standard_error(self.standard_error_entry.text());
        file_data.set_wanted_by(self.wanted_by_entry.text());

        file_data.sort();
    }

    pub fn update_from_file_content(&self, content: &str) {
        let Some(data) = UnitFileData::from_content(content) else {
            return;
        };

        self.description_entry.set_text(data.description());
        self.unit_after.set_subtitle(data.after());
        self.unit_wants.set_subtitle(data.wants());

        if let Some(env) = data.environment() {
            let mut to_remove = Vec::new();
            let mut to_add = Vec::new();
            {
                let w_track = self.widget_track.borrow();
                let w_it = w_track
                    .get(ENVIRONMENT)
                    .map(|v| v.iter())
                    .unwrap_or_default();
                for (i, v) in env.iter().zip_longest(w_it).enumerate() {
                    match v {
                        EitherOrBoth::Both(s, w) => {
                            let Some(entry) = w.downcast_ref::<adw::EntryRow>() else {
                                warn!("bad downcast");
                                continue;
                            };
                            entry.set_text(s.as_str());
                        }
                        EitherOrBoth::Left(s) => {
                            to_add.push(s);
                        }
                        EitherOrBoth::Right(w) => {
                            if i != 0 {
                                to_remove.push(w.clone())
                            } else {
                                self.environment_entry.set_text("");
                            }
                        }
                    };
                }
            }
            for s in to_add {
                self.add_entry(ENVIRONMENT).set_text(s.as_str());
            }
            for w in to_remove {
                self.remove_entry(ENVIRONMENT, &w);
            }
        } else {
            self.environment_entry.set_text("");
        }

        self.exec_start_entry.set_text(data.exec_start());
        self.exec_reload_entry.set_text(data.exec_reload());
        self.working_directory_entry
            .set_text(data.working_directory());

        self.cpu_quota_entry.set_text(data.cpu_quota());
        self.memory_high_entry.set_text(data.memory_high());

        self.user_combo.set_subtitle(data.user());
        self.group_combo.set_subtitle(data.group());

        self.restart_policy_combo.set_subtitle(data.restart());

        self.standard_output_entry.set_text2(data.standard_output());
        self.standard_error_entry.set_text2(data.standard_error());
        self.wanted_by_entry.set_text(data.wanted_by());

        self.file_data.replace(data);
    }
}

common_methods!(CreatorPageServiceImp);

impl WidgetImpl for CreatorPageServiceImp {}

impl NavigationPageImpl for CreatorPageServiceImp {}

fn escape(file_path: &mut String) {
    if file_path.contains(char::is_whitespace) {
        file_path.insert(0, '"');
        file_path.push('"');
    }
}

#[cfg(test)]
mod tests {

    use test_base::init_logs;

    use super::*;

    #[test]
    fn test_cpu_quota() {
        init_logs();
        let re = Regex::new(VALIDATE_CPU_QUOTA_REGEX).unwrap();

        assert!(re.is_match("50%"));
        assert!(!re.is_match("50"));
        assert!(re.is_match("33.33%"));
    }

    #[test]
    fn test_memory_hight() {
        init_logs();
        let re = Regex::new(VALIDATE_MEMORY_HIGH_REGEX).unwrap();

        assert!(re.is_match("50K"));
        assert!(!re.is_match("50Kb"));
        assert!(re.is_match("50%"));
        assert!(re.is_match("50"));
        assert!(!re.is_match("33.22"));
    }
}
