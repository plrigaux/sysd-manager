use crate::{
    systemd_gui::new_settings,
    upgrade,
    utils::{
        palette::{green, red},
        ztool::{get_array_str, value_to},
    },
    widget::{close_window_shortcut, creator::CreateUnitErr},
};
use adw::{prelude::*, subclass::window::AdwWindowImpl};
use base::enums::UnitDBusLevel;
use gettextrs::pgettext;
use glib::GString;
use gtk::{
    glib::{self},
    subclass::{
        prelude::*,
        widget::{CompositeTemplateClass, CompositeTemplateInitializingExt, WidgetImpl},
    },
};
use regex::Regex;
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};
use systemd::data::UnitInfo;
use tokio::fs;
use tracing::{error, info, warn};

const LOG_LEVELS: &[&str; 8] = &[
    "emerg", "alert", "crit", "err", "warning", "notice", "info", "debug",
];

const LOG_TARGETS: &[&str; 6] = &[
    "console",
    "console-prefixed",
    "kmsg",
    "journal-or-kmsg",
    "auto",
    "null",
];

const ENVIRONMENT: &str = "Environment";
const LOGTARGET: &str = "LogTarget";
const LOGLEVEL: &str = "LogLevel";
const WINDOW_SIZE: &str = "systemd-manager-window-size";
const ENV_VAR_RX: &str = r"^([a-zA-Z_][a-zA-Z0-9_]*)=(.*)";

#[derive(Default, gtk::CompositeTemplate)]
#[template(resource = "/io/github/plrigaux/sysd-manager/systemd_manager.ui")]
pub struct SystemdManagerDialogImp {
    #[template_child]
    window_title: TemplateChild<adw::WindowTitle>,
    #[template_child]
    systemd_manager_stack: TemplateChild<adw::ViewStack>,
    #[template_child]
    file_container: TemplateChild<gtk::Box>,
    #[template_child]
    param_grid: TemplateChild<gtk::Grid>,
    #[template_child]
    log_level_combo_row: TemplateChild<adw::ComboRow>,
    #[template_child]
    log_target_combo_row: TemplateChild<adw::ComboRow>,
    #[template_child]
    reset_button: TemplateChild<gtk::Button>,
    #[template_child]
    apply_button: TemplateChild<gtk::Button>,
    #[template_child]
    environment_var_group: TemplateChild<adw::PreferencesGroup>,
    #[template_child]
    toast_overlay: TemplateChild<adw::ToastOverlay>,

    properties: RefCell<HashMap<String, zbus::OwnedVariant>>,
    level: Cell<UnitDBusLevel>,
    env_regex: OnceCell<Regex>,
}

#[gtk::template_callbacks]
impl SystemdManagerDialogImp {
    fn set_config_label(&self, label: &str, row: i32) {
        let label = gtk::Label::builder()
            .label(label)
            .xalign(0.0)
            .yalign(0.0)
            .build();
        self.param_grid.attach(&label, 0, row, 1, 1);
    }

    fn set_config_value(&self, label: &str, row: i32) {
        let label = gtk::Label::builder()
            .label(label)
            .xalign(0.0)
            .use_markup(true)
            .wrap(true)
            .selectable(true)
            .build();
        self.param_grid.attach(&label, 1, row, 1, 1);
    }

    fn fill_data(&self) {
        // safely remove all children from a GtkGrid
        while let Some(child) = self.param_grid.first_child() {
            self.param_grid.remove(&child);
        }

        let map = self.properties.borrow();

        let mut row = 0;
        let param_label = pgettext("manager", "Version");
        self.set_config_label(&param_label, row);

        let data_label = get_var(&map, "Version");
        self.set_config_value(data_label, row);

        row += 1;

        let param_label = pgettext("manager", "Architecture");
        self.set_config_label(&param_label, row);
        let data_label = get_var(&map, "Architecture");
        self.set_config_value(data_label, row);

        let features = get_var(&map, "Features");

        let red = red().get_color();
        let green = green().get_color();
        let mut color_features = String::new();

        for feature in features.split(' ') {
            let color = if feature.starts_with('+') { green } else { red };

            color_features.push_str("<span fgcolor='");
            color_features.push_str(color);
            color_features.push_str("'>");
            color_features.push_str(feature);
            color_features.push_str("</span> ");
        }

        row += 1;
        //Detail section title
        let param_label = pgettext("manager", "Features");
        self.set_config_label(&param_label, row);

        self.set_config_value(&color_features, row);

        row += 1;
        //Detail section title
        let param_label = pgettext("manager", "Log Level");
        self.set_config_label(&param_label, row);

        let log_level = get_var(&map, LOGLEVEL);
        self.set_config_value(log_level, row);

        row += 1;
        //Detail section title
        let param_label = pgettext("manager", "Log Target");
        self.set_config_label(&param_label, row);

        let log_level = get_var(&map, LOGTARGET);
        self.set_config_value(log_level, row);

        row += 1;
        //Detail section title
        let param_label = pgettext("manager", "Environment Variables");
        self.set_config_label(&param_label, row);

        let env_vars = get_vars(&map, ENVIRONMENT);
        let env_vars = str_array_to_string(&env_vars);
        self.set_config_value(&env_vars, row);

        row += 1;
        //Detail section title
        let param_label = pgettext("manager", "Unit Paths");
        self.set_config_label(&param_label, row);

        let path_label_text = get_path(map);

        self.set_config_value(&path_label_text, row);
    }

    pub(crate) fn set_level(&self, level: base::enums::UnitDBusLevel) {
        self.level.set(level);
        self.window_title.set_subtitle(&level.nice_label());

        let unit = UnitInfo::from_unit_key("systemd.manager", level);

        let file_path = match level {
            UnitDBusLevel::UserSession => "/etc/systemd/user.conf",
            _ => "/etc/systemd/system.conf",
        };

        unit.set_file_path(Some(file_path));
    }

    pub fn save_window_context(&self) -> Result<(), glib::BoolError> {
        let size = self.obj().default_size().to_variant();

        let settings = new_settings();

        settings.set_value(WINDOW_SIZE, &size)?;

        Ok(())
    }

    fn load_window_size(&self) {
        // Get the window state from `settings`
        let settings = new_settings();

        let size = settings.value(WINDOW_SIZE);

        let (width, height) = size.get::<(i32, i32)>().unwrap();

        // Set the size of the window
        self.obj().set_default_size(width, height);
    }

    fn write_file_section(&self, title_label: &str, files: Vec<String>) {
        self.write_file_section_sub(title_label, files, "title-2")
    }

    fn write_file_section_sub(&self, title_label: &str, files: Vec<String>, section_style: &str) {
        if !files.is_empty() {
            let link = gtk::Label::builder()
                .label(title_label)
                .halign(gtk::Align::Start)
                .css_classes([section_style])
                .build();
            self.file_container.append(&link);
        }

        for preset_file in files {
            let link = gtk::LinkButton::builder()
                .uri(format!("file://{}", preset_file))
                .label(preset_file)
                .halign(gtk::Align::Start)
                .build();
            self.file_container.append(&link);
        }
    }

    fn set_controls_values(&self) {
        let map = self.properties.borrow();
        let log_level = get_var(&map, LOGLEVEL);

        if let Some((index, _)) = LOG_LEVELS
            .iter()
            .enumerate()
            .find(|(_, lv)| **lv == log_level)
        {
            self.log_level_combo_row.set_selected(index as u32);
        } else {
            warn!("Log Level in not found for value {:?}", log_level);
            self.log_level_combo_row.set_sensitive(false);
        }

        let log_target = get_var(&map, LOGTARGET);

        if let Some((index, _)) = LOG_TARGETS
            .iter()
            .enumerate()
            .find(|(_, lv)| **lv == log_target)
        {
            self.log_target_combo_row.set_selected(index as u32);
        } else {
            warn!("Log Target not found for value {:?}", log_target);
            self.log_target_combo_row.set_sensitive(false);
        }

        while let Some(child) = self.environment_var_group.row(0) {
            self.environment_var_group.remove(&child);
        }

        let mut environments = get_vars(&map, ENVIRONMENT);
        environments.sort();
        if environments.is_empty() {
            self.new_environment_variable_entry("");
        } else {
            for env in environments {
                self.new_environment_variable_entry(env);
            }
        }
    }

    fn new_environment_variable_entry(&self, env: &str) {
        let remove_entry_button = gtk::Button::builder()
            .icon_name("edit-delete-symbolic")
            .css_classes(["flat", "circular"])
            .valign(gtk::Align::Center)
            .halign(gtk::Align::Center)
            .build();

        let this = self.downgrade();
        remove_entry_button.connect_clicked(move |b| {
            let this = upgrade!(this);

            let mut parent_widget = b.clone().upcast::<gtk::Widget>();
            while let Some(parent) = parent_widget.parent() {
                if "AdwEntryRow" == parent.type_().name() {
                    if let Some(s) = parent.next_sibling() {
                        s.grab_focus();
                    } else if let Some(ps) = parent.prev_sibling() {
                        ps.grab_focus();
                    }
                    this.environment_var_group.remove(&parent);
                    break;
                }
                parent_widget = parent;
            }
        });

        let entry = adw::EntryRow::builder()
            .title(Self::entry_title_env_var())
            .text(env)
            .build();

        entry.add_suffix(&remove_entry_button);

        let event_focus = gtk::EventControllerFocus::new();
        let this = self.downgrade();
        event_focus.connect_leave(move |event| {
            if let Some(entry) = event.widget().and_downcast_ref::<adw::EntryRow>() {
                let this = upgrade!(this);
                this.validate_environmental_variable(entry);
            }
        });
        entry.add_controller(event_focus);
        let this = self.downgrade();
        entry.connect_changed(move |entry| {
            let this = upgrade!(this);
            this.validate_environmental_variable(entry);
        });
        self.environment_var_group.add(&entry);
    }

    fn entry_title_env_var() -> String {
        //Systemd Manager Entry title
        pgettext("manager", "Environment variable")
    }

    #[template_callback]
    fn add_new_environment_variable_clicked(&self, _button: gtk::Button) {
        self.new_environment_variable_entry("");
    }

    fn get_param_value(&self, key: &str) -> String {
        let map = self.properties.borrow();
        let s_value = get_var(&map, key);
        s_value.to_owned()
    }

    fn env_get_regex(&self) -> &Regex {
        self.env_regex
            .get_or_init(|| Regex::new(ENV_VAR_RX).expect("Valid Regex"))
    }

    fn validate_environmental_variable(&self, entry: &adw::EntryRow) {
        let text = entry.text();
        let text = text.trim();

        let rg = self.env_get_regex();
        let name_err = if let Some(_capture) = rg.captures(text) {
            CreateUnitErr::NoErr
        } else {
            CreateUnitErr::Malformed
        };

        CreateUnitErr::apply_validation_result(entry, &name_err, &Self::entry_title_env_var());
    }

    fn find_and_fill_data(&self) {
        let systemd_manager_window = self.downgrade();
        glib::spawn_future_local(async move {
            let systemd_manager_window = upgrade!(systemd_manager_window);
            match systemd::fetch_systemd_manager_properties(systemd_manager_window.level.get()) {
                Ok(map) => {
                    systemd_manager_window.properties.replace(map);
                    systemd_manager_window.fill_data();
                    systemd_manager_window.set_controls_values();
                }
                Err(e) => error!("Fail to retreive Systemd Manager Properties: {e:?}"),
            }
        });
    }
}

fn get_path(map: std::cell::Ref<'_, HashMap<String, zbus::OwnedVariant>>) -> String {
    let mut paths = get_vars(&map, "UnitPath");

    paths.sort();

    str_array_to_string(&paths)
}

fn str_array_to_string(values: &[&str]) -> String {
    values.join("\n")
}

fn get_var<'a>(map: &'a HashMap<String, zbus::OwnedVariant>, key: &'a str) -> &'a str {
    map.get(key)
        .or_else(|| {
            warn!("key {key} not found!");
            None
        })
        .map(|v| value_to::<&str>(v))
        .unwrap_or_default()
}

fn get_vars<'a>(map: &'a HashMap<String, zbus::OwnedVariant>, key: &'a str) -> Vec<&'a str> {
    let Some(v) = map.get(key) else {
        warn!("key {key} not found!");
        return vec![];
    };

    get_array_str(v)
}

// The central trait for subclassing a GObject
#[glib::object_subclass]
impl ObjectSubclass for SystemdManagerDialogImp {
    const NAME: &'static str = "SystemdManagerDialog";
    type Type = super::SystemdManagerDialog;
    type ParentType = adw::Window;

    fn class_init(klass: &mut Self::Class) {
        // The layout manager determines how child widgets are laid out.
        klass.bind_template();
        klass.bind_template_callbacks();
    }

    fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
        obj.init_template();
    }
}

impl ObjectImpl for SystemdManagerDialogImp {
    fn constructed(&self) {
        self.parent_constructed();
        info!("New Systemd Manager");
        close_window_shortcut(self.obj().as_ref());
        self.load_window_size();

        self.obj().connect_show(|systemd_manager_window| {
            info!("Show Systemd Manager Dialog");
            systemd_manager_window.imp().find_and_fill_data();
        });

        let dialog_weak_ref = self.downgrade();
        glib::spawn_future_local(async move {
            let dialog = upgrade!(dialog_weak_ref);

            let (system_files, user_files) = systemd::runtime().block_on(get_conf());
            let (system_dropins, user_dropins) = systemd::runtime().block_on(get_dropins());

            let title_label = pgettext("manager", "Configuration System");
            dialog.write_file_section(&title_label, system_files);

            let title_label = pgettext("manager", "Drop-ins");
            dialog.write_file_section_sub(&title_label, system_dropins, "title-4");

            let title_label = pgettext("manager", "Configuration User");
            dialog.write_file_section(&title_label, user_files);

            let title_label = pgettext("manager", "Drop-ins");
            dialog.write_file_section_sub(&title_label, user_dropins, "title-4");

            let dbus_policies = systemd::runtime().block_on(get_dbus_policies());
            let title_label = pgettext("manager", "D-Bus Policies");
            dialog.write_file_section(&title_label, dbus_policies);
        });

        let dialog_weak_ref = self.downgrade();
        glib::spawn_future_local(async move {
            let dialog = upgrade!(dialog_weak_ref);
            let preset_files = systemd::runtime().block_on(get_preset());

            let title_label = pgettext("manager", "Preset");
            dialog.write_file_section(&title_label, preset_files);
        });

        let string_list = gtk::StringList::new(LOG_LEVELS);
        self.log_level_combo_row.set_model(Some(&string_list));
        let string_list = gtk::StringList::new(LOG_TARGETS);
        self.log_target_combo_row.set_model(Some(&string_list));

        let this = self.downgrade();
        self.reset_button.connect_clicked(move |_b| {
            let this = upgrade!(this);
            this.set_controls_values();
        });

        let this = self.downgrade();
        self.apply_button.connect_clicked(move |_b| {
            enum Apply {
                LogLevel(bool),
                LogTarget(bool),
                Env(bool),
            }

            impl Apply {
                fn message(&self) -> String {
                    match self {
                        Apply::LogLevel(success) => self.build_msg(*success),
                        Apply::LogTarget(success) => self.build_msg(*success),
                        Apply::Env(success) => self.build_msg(*success),
                    }
                }

                fn main_message(&self) -> String {
                    match self {
                        Apply::LogLevel(_) => {
                            //Action toast message
                            pgettext("manager", "Update Log Level")
                        }
                        Apply::LogTarget(_) => {
                            //Action toast message
                            pgettext("manager", "Update Log Target")
                        }
                        Apply::Env(_) => {
                            //Action toast message
                            pgettext("manager", "Update Environmental Variables")
                        }
                    }
                }

                fn build_msg(&self, success: bool) -> String {
                    let msg = self.main_message();

                    let s = if success {
                        let m = pgettext("manager", "Success");
                        format!("<green>{m}</green>")
                    } else {
                        let m = pgettext("manager", "Failed");
                        format!("<reed>{m}</red>")
                    };

                    format!("{} {}", msg, s)
                }
            }

            let mut applies = Vec::with_capacity(3);

            let this = upgrade!(this);
            {
                let log_level = this.get_param_value(LOGLEVEL);

                let index = this.log_level_combo_row.selected() as usize;

                let selected_log_level = LOG_LEVELS.get(index);

                if selected_log_level != Some(&log_level.as_str())
                    && let Some(log_level) = selected_log_level
                {
                    if let Err(err) =
                        systemd::manager_set_log_level_block(this.level.get(), log_level)
                    {
                        error!(
                            "Setting log_level {} on manager {} Failed! {:?}",
                            log_level,
                            this.level.get(),
                            err
                        );
                        applies.push(Apply::LogLevel(false));
                    } else {
                        if let Ok(v) = zbus::Variant::new(log_level).try_into_owned() {
                            let mut map = this.properties.borrow_mut();
                            map.insert(LOGLEVEL.to_owned(), v.to_owned());
                        }
                        applies.push(Apply::LogLevel(true));
                    }
                }
            }

            {
                let log_target = this.get_param_value(LOGTARGET);

                let index = this.log_target_combo_row.selected() as usize;

                let selected_log_target = LOG_TARGETS.get(index);

                if selected_log_target != Some(&log_target.as_str())
                    && let Some(log_target) = selected_log_target
                {
                    if let Err(err) =
                        systemd::manager_set_log_target_block(this.level.get(), log_target)
                    {
                        error!(
                            "Setting log_target {} on manager {} Failed! {:?}",
                            log_target,
                            this.level.get(),
                            err
                        );
                        applies.push(Apply::LogTarget(false));
                    } else {
                        if let Ok(v) = zbus::Variant::new(log_target).try_into_owned() {
                            let mut map = this.properties.borrow_mut();
                            map.insert(LOGTARGET.to_owned(), v.to_owned());
                        }
                        applies.push(Apply::LogTarget(true));
                    }
                }
            }

            {
                let map = this.properties.borrow();
                let rx = this.env_get_regex();
                let mut current_environments: BTreeMap<String, String> =
                    get_vars(&map, ENVIRONMENT)
                        .into_iter()
                        .filter_map(|env_var| {
                            rx.captures(env_var)
                                .map(|c| (c[1].to_owned(), c[2].to_owned()))
                        })
                        .collect();

                let mut index = 0;
                let mut assignements = Vec::new();
                while let Some(entry) = this.environment_var_group.row(index) {
                    index += 1;
                    let Some(entry_row) = entry.downcast_ref::<adw::EntryRow>() else {
                        warn!("bad downcast");
                        continue;
                    };

                    let mut text = entry_row.text();
                    let textt = text.trim();
                    if textt.len() != text.len() {
                        text = textt.into();
                    }

                    if text.is_empty() {
                        //Do nothing
                    } else if let Some(c) = rx.captures(&text) {
                        let key = &c[1];
                        let value = &c[2];

                        if let Some(current_value) = current_environments.remove(key) {
                            if current_value != value {
                                assignements.push(text);
                            }
                        } else {
                            assignements.push(text);
                        }
                    } else {
                        warn!("user environment malformed {:?}", text);
                    }
                }

                let mut update = true;
                let result = if !current_environments.is_empty() && !assignements.is_empty() {
                    let assignements: Vec<&str> =
                        assignements.iter().map(GString::as_str).collect();
                    let names: Vec<&str> =
                        current_environments.keys().map(String::as_str).collect();
                    systemd::manager_unset_and_set_environment_block(
                        this.level.get(),
                        &names,
                        &assignements,
                    )
                } else if !current_environments.is_empty() {
                    let names: Vec<&str> =
                        current_environments.keys().map(String::as_str).collect();
                    systemd::manager_unset_environment_block(this.level.get(), &names)
                } else if !assignements.is_empty() {
                    let assignements: Vec<&str> =
                        assignements.iter().map(GString::as_str).collect();
                    systemd::manager_set_environment_block(this.level.get(), &assignements)
                } else {
                    update = false;
                    Ok(())
                };

                if let Err(err) = result {
                    warn!("Environment variable Error {:?}", err);
                    applies.push(Apply::Env(false));
                } else if update {
                    applies.push(Apply::Env(true));
                }
            }

            if applies.is_empty() {
                let msg = pgettext("manager", "No updates");
                crate::widget::add_toast_message(&msg, true, None, &this.toast_overlay);
            } else {
                for apply in applies {
                    let msg = apply.message();
                    crate::widget::add_toast_message(&msg, true, None, &this.toast_overlay);
                }
            }

            this.find_and_fill_data();
        });
    }
}

async fn get_preset() -> Vec<String> {
    let preset_dir = [
        "/etc/systemd/system-preset",
        "/run/systemd/system-preset",
        "/usr/local/lib/systemd/system-preset",
        "/usr/lib/systemd/system-preset",
        "/etc/systemd/user-preset",
        "/run/systemd/user-preset",
        "/usr/local/lib/systemd/user-preset",
        "/usr/lib/systemd/user-preset",
        "/etc/systemd/initrd-preset",
        "/run/systemd/initrd-preset",
        "/usr/local/lib/systemd/initrd-preset",
        "/usr/lib/systemd/initrd-preset",
    ];
    let mut files = Vec::new();

    for dir in preset_dir {
        if let Err(e) = find_files(dir, "preset", &mut files).await {
            warn!("find preset file error {:?}", e);
        }
    }
    files
}

async fn find_files<T>(dir: T, extension: &str, results: &mut Vec<String>) -> std::io::Result<()>
where
    PathBuf: From<T>,
{
    let dir = PathBuf::from(dir);

    if !dir.is_dir() {
        return Ok(());
    }

    let mut entries = fs::read_dir(dir).await?;

    let mut dir_files = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();

        if path.is_file()
            && let Some(ext) = path.extension()
            && ext == extension
        {
            dir_files.push(path.to_string_lossy().to_string());
        }
    }

    dir_files.sort();

    results.append(&mut dir_files);
    Ok(())
}

async fn get_conf() -> (Vec<String>, Vec<String>) {
    let conf_dir = [
        "/etc/systemd/",
        "/run/systemd/",
        "/usr/local/lib/systemd/",
        "/usr/lib/systemd/",
    ];

    let mut system_files = Vec::new();
    let mut user_files = Vec::new();

    if let Some(home) = std::env::home_dir() {
        let file = home.join(".config/systemd/user.conf");

        if file.exists() {
            user_files.push(file.to_string_lossy().to_string());
        }
    }

    for dir in conf_dir {
        let dir = PathBuf::from(dir);

        if !dir.is_dir() {
            continue;
        }

        let file = dir.join("system.conf");

        if file.exists() {
            system_files.push(file.to_string_lossy().to_string());
        }

        let file = dir.join("user.conf");

        if file.exists() {
            user_files.push(file.to_string_lossy().to_string());
        }
    }

    (system_files, user_files)
}

async fn get_dropins() -> (Vec<String>, Vec<String>) {
    let conf_dir = [
        "/etc/systemd/",
        "/run/systemd/",
        "/usr/local/lib/systemd/",
        "/usr/lib/systemd/",
    ];

    let mut system_dropins = Vec::new();
    let mut user_dropins = Vec::new();

    for dir in conf_dir {
        let dir = PathBuf::from(dir);

        if !dir.is_dir() {
            continue;
        }

        let d_dir = dir.join("system.conf.d");

        if let Err(e) = find_files(d_dir, "conf", &mut system_dropins).await {
            warn!("find dropin file error {:?}", e);
        }

        let d_dir = dir.join("user.conf.d");

        if let Err(e) = find_files(d_dir, "conf", &mut user_dropins).await {
            warn!("find dropin file error {:?}", e);
        }
    }
    (system_dropins, user_dropins)
}

async fn get_dbus_policies() -> Vec<String> {
    let conf_dir = [
        "/usr/share/dbus-1/system.d/org.freedesktop.systemd1.conf",
        "/etc/dbus-1/system.d/org.freedesktop.systemd1.conf",
    ];

    let mut system_dropins = Vec::new();

    for file in conf_dir {
        let filep = PathBuf::from(file);

        if filep.is_file() {
            system_dropins.push(file.to_string());
        }
    }
    system_dropins
}

impl WidgetImpl for SystemdManagerDialogImp {}
impl WindowImpl for SystemdManagerDialogImp {
    fn close_request(&self) -> glib::Propagation {
        if let Err(err) = self.save_window_context() {
            error!("Failed to save window state {:?}", err);
        }

        self.parent_close_request();
        glib::Propagation::Proceed
    }
}
impl AdwWindowImpl for SystemdManagerDialogImp {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_env_var_validation() {
        assert_env_var_rx("a=b", "a", "b");
        assert_env_var_rx("_=bsdfasd asdfasdf", "_", "bsdfasd asdfasdf");
    }

    fn assert_env_var_rx(param: &str, key: &str, value: &str) {
        let rx = Regex::new(ENV_VAR_RX).expect("Valid Regex");
        let c = rx.captures(param);
        assert!(c.is_some());
        let c = c.unwrap();
        assert_eq!(&c[1], key);
        assert_eq!(&c[2], value);
    }
}
