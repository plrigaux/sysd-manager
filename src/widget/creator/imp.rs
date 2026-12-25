use super::UnitCreatorWindow;
use crate::{
    systemd_gui::new_settings,
    upgrade,
    widget::{
        app_window::AppWindow,
        close_window_shortcut_no_escape,
        creator::{
            ACTION_CREATOR_AVANCED_MODE, ACTION_CREATOR_CREATE, ACTION_CREATOR_FILE,
            ACTION_CREATOR_NEXT, ACTION_CREATOR_PREVIOUS, ACTION_CREATOR_UNIT_BUS,
            ACTION_CREATOR_UNIT_TYPE_SELECTION, CreateUnitErr, PageType, SaveUnit, UnitCreateType,
            VALID_UNIT_NAME, common, creator_page_launch::CreatorPageLaunch,
            creator_page_mount::CreatorPageMount, creator_page_service::CreatorPageService,
            creator_page_timer::CreatorPageTimer, first_page::UnitCreatorFirstPage,
            navigation_row::NavigationRow, unit_file_creator_page::UnitFileCreatorPage,
        },
    },
};
use adw::{prelude::*, subclass::window::AdwWindowImpl};
use base::enums::UnitDBusLevel;
use gettextrs::pgettext;
use gio::{SimpleActionGroup, prelude::ActionMapExtManual};
use gtk::{TemplateChild, gio, glib, subclass::prelude::*};
use regex::Regex;
use std::{
    cell::{Cell, OnceCell, Ref, RefCell},
    collections::BTreeSet,
    path::PathBuf,
    str::FromStr,
};
use systemd::{errors::SystemdErrors, format2};
use tracing::{debug, error, info, warn};

// const PROPERTY_NAME: &str = "creation-type";

const WINDOW_SIZE: &str = "create-unit-window-size";
#[derive(Default, gtk::CompositeTemplate, glib::Properties)]
#[template(resource = "/io/github/plrigaux/sysd-manager/creator.ui")]
#[properties(wrapper_type = super::UnitCreatorWindow)]
pub struct UnitCreatorWindowImp {
    #[template_child]
    window_title: TemplateChild<adw::WindowTitle>,

    #[template_child]
    navigation: TemplateChild<adw::NavigationView>,

    #[template_child]
    banner: TemplateChild<adw::Banner>,

    #[template_child]
    toast_overlay: TemplateChild<adw::ToastOverlay>,

    #[template_child]
    nav_row: TemplateChild<NavigationRow>,

    #[template_child]
    advanced_mode: TemplateChild<gtk::CheckButton>,

    pub(super) app_window: OnceCell<AppWindow>,
    start_page: OnceCell<UnitCreatorFirstPage>,
    timer_page: OnceCell<CreatorPageTimer>,
    service_page: OnceCell<CreatorPageService>,
    mount_page: OnceCell<CreatorPageMount>,
    first_page: OnceCell<UnitCreatorFirstPage>,
    last_page: OnceCell<CreatorPageLaunch>,

    // #[property(get, set=Self::set_creation_unit_type, default)]
    pub(super) creation_type: Cell<UnitCreateType>,

    #[property(get, set=Self::set_page_type, default)]
    pub(super) page_type: Cell<PageType>,

    #[property(get, set=Self::set_bus_level, default)]
    pub(super) level: Cell<UnitDBusLevel>,

    pub(super) system_file_list: RefCell<BTreeSet<String>>,
    pub(super) session_file_list: RefCell<BTreeSet<String>>,

    pub(super) system_file_list_model: RefCell<gtk::StringList>,
    pub(super) session_file_list_model: RefCell<gtk::StringList>,

    pub(super) action_group: RefCell<SimpleActionGroup>,
    valid_unit_name_rx: OnceCell<Regex>,
}

#[glib::object_subclass]
impl ObjectSubclass for UnitCreatorWindowImp {
    const NAME: &'static str = "UnitCreatorWindow";
    type Type = UnitCreatorWindow;
    type ParentType = adw::Window;

    fn class_init(klass: &mut Self::Class) {
        // The layout manager determines how child widgets are laid out.
        // let _ = NavigationRow::new();
        klass.bind_template();
        // klass.bind_template_callbacks();
    }

    fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
        obj.init_template();
    }
}

impl UnitCreatorWindowImp {
    pub(super) fn unit_file_list(&self) -> Result<Ref<'_, BTreeSet<String>>, CreateUnitErr> {
        if let Some(state) = self
            .obj()
            .action_group()
            .action_state(&ACTION_CREATOR_UNIT_BUS[8..])
        {
            let level: UnitDBusLevel = (&state).into();
            let unit_names = match level {
                UnitDBusLevel::System | UnitDBusLevel::Both => self.system_file_list.borrow(),
                UnitDBusLevel::UserSession => self.session_file_list.borrow(),
            };

            Ok(unit_names)
        } else {
            Err(CreateUnitErr::Unknown)
        }
    }

    pub(super) fn init_unit_creation(&self, unit_type: &str) {
        let page = match UnitCreateType::from_str(unit_type) {
            Ok(unit_create_type) => {
                self.set_creation_unit_type(unit_create_type);
                match unit_create_type {
                    UnitCreateType::Service => PageType::Service,
                    UnitCreateType::ServiceTimer => PageType::Service,
                    UnitCreateType::Timer => PageType::Timer,
                    UnitCreateType::Mount => PageType::Mount,
                }
            }
            Err(_) => PageType::Start,
        };
        self.set_page_type(page);
        //FIXME Workaround Adwaita-CRITICAL ** Page with the tag 'first-page' is already in navigation stack
        if page != PageType::Start {
            self.navigation.push_by_tag(page.id());
        }
    }

    pub(super) fn set_creation_unit_type(&self, unit_type: UnitCreateType) {
        self.creation_type.set(unit_type);
        // self.insert_page(&unit_type);
        self.update_window_subtitle();

        self.first_page().set_creation_unit_type(unit_type);
        if matches!(
            unit_type,
            UnitCreateType::Service | UnitCreateType::ServiceTimer
        ) {
            self.service_page().set_level(self.level.get());
        }
    }

    fn update_window_subtitle(&self) {
        self.window_title.set_subtitle(&format!(
            "{} - {}",
            self.creation_type.get().title(),
            self.level.get().nice_label()
        ));
    }

    fn first_page(&self) -> &UnitCreatorFirstPage {
        self.first_page.get_or_init(UnitCreatorFirstPage::new)
    }

    fn last_page(&self) -> &CreatorPageLaunch {
        self.last_page.get_or_init(CreatorPageLaunch::new)
    }

    pub fn service_page(&self) -> &CreatorPageService {
        self.service_page.get_or_init(CreatorPageService::new)
    }

    fn timer_page(&self) -> &CreatorPageTimer {
        self.timer_page.get_or_init(CreatorPageTimer::new)
    }

    fn mount_page(&self) -> &CreatorPageMount {
        self.mount_page.get_or_init(CreatorPageMount::new)
    }

    fn next(&self) -> Option<&'static str> {
        let creation_type = self.creation_type.get();

        let is_valid = match self.page_type.get() {
            PageType::Start if let Some(page) = self.start_page.get() => {
                if matches!(creation_type, UnitCreateType::Mount) {
                    true
                } else {
                    page.validate()
                }
            }
            PageType::Mount => self.mount_page().validate(),
            PageType::Service => self.service_page().validate(),
            PageType::Timer => self.timer_page().validate(),
            _ => true,
        };

        if is_valid {
            self.page_type.get().next(creation_type)
        } else {
            None
        }
    }

    fn set_page_type(&self, page: PageType) {
        self.page_type.set(page);
        self.nav_row.set_page_type(page, self.creation_type.get());
    }

    pub fn set_bus_level(&self, level: UnitDBusLevel) {
        debug!("Set level {}", level);
        self.level.set(level);

        let creation_window = self.obj().clone();
        glib::spawn_future_local(async move {
            creation_window.imp().fill_unit_files().await;
        });

        self.update_window_subtitle();
        self.service_page().set_level(level);
        self.timer_page().set_level(level);
        self.mount_page().set_level(level);
        self.first_page().set_level(level);
    }

    async fn fill_unit_files(&self) {
        let level = self.level.get();
        {
            let set = match level {
                UnitDBusLevel::System | UnitDBusLevel::Both => self.system_file_list.borrow(),
                UnitDBusLevel::UserSession => self.session_file_list.borrow(),
            };
            if !set.is_empty() {
                return;
            }
        }

        let (sender, receiver) = tokio::sync::oneshot::channel();
        crate::systemd::runtime().spawn(async move {
            let response = systemd::list_unit_files(level).await;
            if let Err(e) = sender.send(response) {
                error!("Channel closed unexpectedly: {e:?}");
            }
        });

        let Ok(response) = receiver.await else {
            error!("Tokio channel dropped");
            return;
        };

        match response {
            Ok(systemd::ListUnitResponse::File(_, list)) => {
                let (mut set, model) = match level {
                    UnitDBusLevel::System | UnitDBusLevel::Both => (
                        self.system_file_list.borrow_mut(),
                        self.system_file_list_model.borrow().clone(),
                    ),
                    UnitDBusLevel::UserSession => (
                        self.session_file_list.borrow_mut(),
                        self.session_file_list_model.borrow().clone(),
                    ),
                };

                for ufile in list.into_iter() {
                    let value = ufile.unit_primary_name();
                    set.insert(value.to_owned());
                }

                let mut vec = set.iter().map(|s| s.as_ref()).collect::<Vec<_>>();
                vec.sort();

                model.splice(0, model.n_items(), &vec);
            }
            Ok(_) => {
                warn!("unreachable");
            }
            Err(err) => warn!("List unit {:?}", err),
        };

        self.timer_page().update_from_unit_info();
        self.service_page().update_from_unit_info();
    }

    pub fn get_trigger_units(&self) -> Ref<'_, BTreeSet<String>> {
        let level = self.level.get();

        match level {
            UnitDBusLevel::System | UnitDBusLevel::Both => self.system_file_list.borrow(),
            UnitDBusLevel::UserSession => self.session_file_list.borrow(),
        }
    }

    pub fn get_trigger_units_model(&self) -> gtk::StringList {
        let level = self.level.get();

        match level {
            UnitDBusLevel::System | UnitDBusLevel::Both => {
                self.system_file_list_model.borrow().clone()
            }
            UnitDBusLevel::UserSession => self.session_file_list_model.borrow().clone(),
        }
    }

    pub fn file_path(&self, create_type: Option<UnitCreateType>) -> Option<PathBuf> {
        let create_type = self.normalize_create_type(create_type);

        let runtime = self.last_page().runtime();
        let user_session = self.level.get().user_session();
        let Ok(dir) = base::file::determine_unit_file_path_dir(runtime, user_session)
            .inspect_err(|err| error!("path error {err:?}"))
        else {
            return None;
        };

        let prefix = self.unit_prefix(create_type);
        Some(dir.join(prefix).with_extension(create_type.suffix()))
    }

    fn unit_prefix(&self, create_type: UnitCreateType) -> glib::GString {
        match create_type {
            UnitCreateType::ServiceTimer | UnitCreateType::Service => self.service_page().prefix(),
            UnitCreateType::Timer => self.timer_page().prefix(),
            UnitCreateType::Mount => self.mount_page().prefix(),
        }
    }

    pub(super) fn unit_name(&self, create_type: Option<UnitCreateType>) -> String {
        let create_type = self.normalize_create_type(create_type);

        let prefix = self.unit_prefix(create_type);
        create_type.full_name(&prefix)
    }

    fn normalize_create_type(&self, create_type: Option<UnitCreateType>) -> UnitCreateType {
        match create_type {
            Some(ct) => ct,
            None => self.creation_type.get(),
        }
    }

    fn save_unit_files(&self) {
        let create_type = self.creation_type.get();

        let file_contents = match create_type {
            UnitCreateType::Service => {
                let Some(file_path) = self.file_path(None) else {
                    error!("No file path");
                    return;
                };
                let content = self.service_page().file_content();
                vec![(file_path, content)]
            }
            UnitCreateType::Timer => {
                let Some(file_path) = self.file_path(None) else {
                    error!("No file path");
                    return;
                };
                let content = self.timer_page().file_content();
                vec![(file_path, content)]
            }
            UnitCreateType::ServiceTimer => {
                let Some(service_file_path) = self.file_path(Some(UnitCreateType::Service)) else {
                    error!("No file path");
                    return;
                };
                let content_s = self.service_page().file_content();

                let Some(file_path) = self.file_path(Some(UnitCreateType::Timer)) else {
                    error!("No file path");
                    return;
                };
                let content = self.timer_page().file_content();
                vec![(service_file_path, content_s), (file_path, content)]
            }
            UnitCreateType::Mount => {
                let Some(file_path) = self.file_path(None) else {
                    error!("No file path");
                    return;
                };
                let content = self.mount_page().file_content();
                vec![(file_path, content)]
            }
        };

        let window = self.obj().clone();
        let user_session = self.level.get().user_session();
        glib::spawn_future_local(async move {
            let (sender, receiver) = tokio::sync::oneshot::channel();

            systemd::runtime().spawn(async move {
                let mut response = Err(SystemdErrors::Custom("No file to save".to_string()));

                for (file_path, content) in file_contents {
                    response =
                        systemd::create_file(user_session, &file_path.to_string_lossy(), &content)
                            .await;

                    if response.is_err() {
                        break;
                    }
                }

                if let Err(e) = sender.send(response) {
                    error!("Channel closed unexpectedly: {e:?}");
                }
            });

            let Ok(response) = receiver.await else {
                error!("Tokio channel dropped");
                return;
            };

            let msg = match response {
                Ok(_) => SaveUnit::Created,
                Err(err) => {
                    warn!("Create Unit Error {err:?}");
                    SaveUnit::CreateError(err)
                }
            };
            window.imp().handle_create_after(msg);
        });
    }

    fn handle_create_after(&self, message: SaveUnit) {
        match message {
            SaveUnit::Created => {
                let unit_name = self.created_unit_name().join(" &amp; ");
                let msg = pgettext("create", "Unit {} Created!");
                let msg = format2!(msg, format!("<unit>{unit_name}</unit>"));
                self.add_toast_message(&msg, true, None);
            }

            SaveUnit::CreateError(ref systemd_errors) => {
                let human_error = systemd_errors.human_error_type();
                let msg = pgettext("create", "Creation Failed! {}");
                let msg = format2!(msg, format!("<red>{human_error}</red>"));
                self.add_toast_message(&msg, true, None);
            }
        }

        self.last_page().handle_create_after(message);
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

    pub(super) fn add_toast_message(
        &self,
        message: &str,
        use_markup: bool,
        action: Option<(&str, String, bool)>,
    ) {
        crate::widget::add_toast_message(message, use_markup, action, &self.toast_overlay)
    }

    fn created_unit_name(&self) -> Vec<String> {
        let creation_type = self.creation_type.get();
        let prefix = self.unit_prefix(creation_type);

        match creation_type {
            UnitCreateType::ServiceTimer => vec![
                UnitCreateType::Service.full_name(&prefix),
                UnitCreateType::Timer.full_name(&prefix),
            ],
            create_type => vec![create_type.full_name(&prefix)],
        }
    }

    pub(super) fn update_unit_prefix(&self, escaped_prefix: String) -> super::CreateUnitErr {
        self.first_page().update_unit_prefix(escaped_prefix)
    }

    pub(super) fn validate_unit_name(
        &self,
        entry: &adw::EntryRow,
        entry_changed: bool,
        fix_name_button: &gtk::Button,
        prefix_title: &str,
    ) -> bool {
        let text = entry.text();
        let text = text.trim();

        let name_err = self.global_validation(text, entry_changed);
        let fix_visible = matches!(
            name_err,
            CreateUnitErr::FileExits | CreateUnitErr::WrongChar
        );
        fix_name_button.set_visible(fix_visible);
        CreateUnitErr::apply_validation_result_error(entry, &name_err, prefix_title, true)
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
            // let window = upgrade_opt!(self.window.get(), CreateUnitErr::Unknown);
            if self.creation_type.get().max_suffix_len() + text.len() > MAX {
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

    fn unit_name_validator(&self) -> &Regex {
        self.valid_unit_name_rx
            .get_or_init(|| regex::Regex::new(VALID_UNIT_NAME).unwrap())
    }
    fn is_fill_exist(&self, unit_prefix: &str) -> bool {
        let Ok(unit_names) = self.unit_file_list() else {
            error!("No unit names");
            return false;
        };

        // Self::contains_prefix(unit_prefix, creation_type, &unit_names)
        let creation_type = self.creation_type.get();
        match creation_type {
            UnitCreateType::ServiceTimer => {
                unit_names.contains(&UnitCreateType::Service.full_name(unit_prefix))
                    || unit_names.contains(&UnitCreateType::Timer.full_name(unit_prefix))
            }
            create_type => unit_names.contains(&create_type.full_name(unit_prefix)),
        }
    }

    pub(super) fn fix_unit_name(&self, entry: &adw::EntryRow) {
        info!("Fixing unit name");

        let text = entry.text();
        let unit_prefix = text.trim();

        match self.global_validation(unit_prefix, true) {
            CreateUnitErr::FileExits => {
                let Some(unit_names) = self.unit_file_list().ok() else {
                    error!("No parent window");
                    return;
                };

                let creation_type = self.creation_type.get();
                if let Some(new_prefix) =
                    common::fix_file_exists(unit_prefix, creation_type, &unit_names)
                {
                    entry.set_text(&new_prefix);
                }
            }
            CreateUnitErr::WrongChar => {
                let replaced_prefix = common::fix_wrong_characters(unit_prefix);
                entry.set_text(&replaced_prefix);
            }
            err => {
                warn!("Can't fix {:?}", err)
            }
        }
    }

    pub(super) fn show_unit(&self, unit_create_type: Option<UnitCreateType>) {
        let create_type = self.normalize_create_type(unit_create_type);
        if create_type == UnitCreateType::ServiceTimer {
            self.show_unit(Some(UnitCreateType::Service));
            self.show_unit(Some(UnitCreateType::Timer));
        } else {
            let unit_name = self.unit_name(unit_create_type);

            let level = self.level.get();

            info!("Opening unit {:?} at level {:?}", unit_name, level);

            let unit = systemd::fetch_unit(level, &unit_name)
                .inspect_err(|e| warn!("Cli unit: {e:?}"))
                .ok();

            if let Some(app_window) = self.app_window.get() {
                app_window.set_unit(unit.as_ref());
            } else {
                warn!("app_window missing");
            }
        }
    }
}

#[glib::derived_properties]
impl ObjectImpl for UnitCreatorWindowImp {
    fn constructed(&self) {
        self.parent_constructed();
        // let s = SimpleActionGroup::new();
        // let first_page = UnitCreatorFirstPage::new(self.obj().downgrade(), PageType::Start);
        let mount_file_page = UnitFileCreatorPage::new(self.obj().downgrade(), PageType::MountFile);
        let service_file_page =
            UnitFileCreatorPage::new(self.obj().downgrade(), PageType::ServiceFile);
        let timer_file_page = UnitFileCreatorPage::new(self.obj().downgrade(), PageType::TimerFile);

        self.navigation.add(self.first_page());
        self.navigation.add(self.last_page());
        self.navigation.add(self.timer_page());
        self.navigation.add(self.service_page());
        self.navigation.add(&service_file_page);
        self.navigation.add(&timer_file_page);
        self.navigation.add(self.mount_page());
        self.navigation.add(&mount_file_page);

        let window = self.obj().downgrade();
        self.service_page().set_window(window);
        let window = self.obj().downgrade();
        self.mount_page().set_window(window);
        let window = self.obj().downgrade();
        self.timer_page().set_window(window);
        let window = self.obj().downgrade();
        self.first_page().set_window(window);
        let window = self.obj().downgrade();
        self.last_page().set_window(window);

        let service_page = self.service_page().downgrade();
        let mount_page = self.mount_page().downgrade();
        let mount_file_page = mount_file_page.downgrade();
        let service_file_page = service_file_page.downgrade();
        let timer_page = self.timer_page().downgrade();
        let timer_file_page = timer_file_page.downgrade();
        close_window_shortcut_no_escape(self.obj().as_ref());
        self.set_page_type(PageType::Start);

        self.banner.set_use_markup(true);
        self.banner.set_css_classes(&["warning", "construction"]);

        self.obj().insert_action_group(
            &ACTION_CREATOR_UNIT_BUS[0..7],
            Some(&self.action_group.borrow().clone()),
        );

        let next: gio::ActionEntry<_> = {
            let window = self.downgrade();
            gio::ActionEntry::builder(&ACTION_CREATOR_NEXT[8..])
                .activate(move |_, _, _| {
                    let this = upgrade!(window);
                    if let Some(next) = this.next() {
                        this.navigation.push_by_tag(next);
                    }
                })
                .build()
        };
        let file: gio::ActionEntry<_> = {
            let window = self.downgrade();
            gio::ActionEntry::builder(&ACTION_CREATOR_FILE[8..])
                .activate(move |_, _, _| {
                    let window = upgrade!(window);
                    match window.page_type.get() {
                        PageType::Service => {
                            window.navigation.push_by_tag(PageType::ServiceFile.id())
                        }

                        PageType::Timer => window.navigation.push_by_tag(PageType::TimerFile.id()),

                        PageType::Mount => window.navigation.push_by_tag(PageType::MountFile.id()),
                        page => {
                            warn!("Page {:?} not handled for File", page)
                        }
                    }
                })
                .build()
        };

        let previous: gio::ActionEntry<_> = {
            let navigation = self.navigation.clone();
            // let creation_window = self.obj().downgrade();
            gio::ActionEntry::builder(&ACTION_CREATOR_PREVIOUS[8..])
                .activate(move |_, _, _| {
                    navigation.pop();
                })
                .build()
        };

        let create: gio::ActionEntry<_> = {
            let window = self.downgrade();
            gio::ActionEntry::builder(&ACTION_CREATOR_CREATE[8..])
                .activate(move |_, _, _| {
                    let this = upgrade!(window);
                    this.save_unit_files();
                })
                .build()
        };

        self.action_group
            .borrow()
            .add_action_entries([next, previous, file, create]);

        let window = self.obj().downgrade();
        self.navigation.connect_visible_page_notify(move |nav| {
            let window = upgrade!(window);
            let new_page: PageType = nav.visible_page_tag().as_deref().into();

            debug!("PAGE {:?} {:?}", new_page, window.page_type());

            match (new_page, window.page_type()) {
                (PageType::ServiceFile, _) => {
                    let service_file_page = upgrade!(service_file_page);
                    let service_page = upgrade!(service_page);
                    service_page.update_view(&service_file_page);
                }
                (PageType::TimerFile, _) => {
                    let timer_file_page = upgrade!(timer_file_page);
                    let timer_page = upgrade!(timer_page);
                    timer_page.update_view(&timer_file_page);
                }
                (PageType::MountFile, _) => {
                    let mount_file_page = upgrade!(mount_file_page);
                    let mount_page = upgrade!(mount_page);
                    mount_page.update_view(&mount_file_page);
                }
                (PageType::Service, PageType::Start | PageType::Launch) => {}
                (_, PageType::ServiceFile) => {
                    let service_file_page = upgrade!(service_file_page);
                    let service_page = upgrade!(service_page);
                    let text = service_file_page.file_text();
                    service_page.update_from_file_content(&text);
                    service_page.validate();
                }
                (_, PageType::TimerFile) => {
                    let timer_file_page = upgrade!(timer_file_page);
                    let timer_page = upgrade!(timer_page);
                    let text = timer_file_page.file_text();
                    timer_page.update_from_file_content(&text);
                    timer_page.set_creation_type(window.creation_type());
                    timer_page.validate();
                }
                (PageType::Timer, _) => {
                    let timer_page = upgrade!(timer_page);
                    timer_page.set_creation_type(window.creation_type());
                }
                (PageType::Mount, PageType::MountFile) => {
                    let mount_file_page = upgrade!(mount_file_page);
                    let mount_page = upgrade!(mount_page);
                    let text = mount_file_page.file_text();
                    mount_page.update_from_file_content(&text);
                }
                (PageType::Launch, _) => {
                    // let last_page = upgrade!(last_page);
                    // last_page.update_page();
                }
                _ => {}
            }
            window.set_page_type(new_page);
        });

        self.load_window_size();

        #[cfg(feature = "flatpak")]
        {
            let window = self.obj().clone();

            glib::spawn_future_local(async move {
                if let Err(err) = systemd::test_flatpak_spawn() {
                    warn!("Flatpak Spawn fail {err:?}");
                    window.imp().banner.set_revealed(true);
                }
            });
        }

        let settings = new_settings();

        let advanced_mode = settings.boolean(&ACTION_CREATOR_AVANCED_MODE[8..]);
        let service_page = self.service_page().clone();
        service_page.advanced_mode(advanced_mode);
        let mount_page = self.mount_page().clone();
        mount_page.advanced_mode(advanced_mode);
        let timer_page = self.timer_page().clone();
        timer_page.advanced_mode(advanced_mode);
        let action = settings.create_action(&ACTION_CREATOR_AVANCED_MODE[8..]);
        action.connect_state_notify(move |action| {
            let advanced = action
                .state()
                .and_then(|v| v.get::<bool>())
                .unwrap_or_default();
            info!("Advanced Mode {}", advanced);
            service_page.advanced_mode(advanced);
            mount_page.advanced_mode(advanced);
            timer_page.advanced_mode(advanced);
        });

        settings
            .bind(
                &ACTION_CREATOR_AVANCED_MODE[8..],
                &self.advanced_mode.get(),
                "active",
            )
            .build();

        let type_selection = settings.string(&ACTION_CREATOR_UNIT_TYPE_SELECTION[8..]);
        let unit_creation_type: UnitCreateType = type_selection.try_into().unwrap_or_default();
        self.set_creation_unit_type(unit_creation_type);

        let creation_type_selection_action =
            settings.create_action(&ACTION_CREATOR_UNIT_TYPE_SELECTION[8..]);
        // let first_page = self.first_page().downgrade();
        let creation_window = self.obj().downgrade();
        creation_type_selection_action.connect_state_notify(move |action| {
            if let Some(state) = action.state().and_then(|state_v| state_v.get::<String>()) {
                // let creation_window = upgrade!(unit_creator_window);
                let creation_window = upgrade!(creation_window);
                // let first_page = upgrade!(first_page);
                // let creation_window = creation_window.imp();
                let unit_creation_type: UnitCreateType = state.try_into().unwrap_or_default();
                creation_window.set_creation_type(unit_creation_type);
                // first_page.validate_entry_changed();
            }
        });
        self.action_group.borrow().add_action(&action);
        self.action_group
            .borrow()
            .add_action(&creation_type_selection_action);

        let creation_unit_bus = settings.create_action(&ACTION_CREATOR_UNIT_BUS[8..]);
        let creation_window = self.downgrade();
        creation_unit_bus.connect_state_notify(move |action| {
            let Some(state) = action.state().and_then(|state_v| state_v.get::<String>()) else {
                warn!("No state");
                return;
            };

            // let creation_window = creation_window.clone();
            let creation_window = upgrade!(creation_window);
            let level: UnitDBusLevel = state.into();
            creation_window.set_bus_level(level);
        });

        self.action_group.borrow().add_action(&creation_unit_bus);

        let unit_bus = settings.string(&ACTION_CREATOR_UNIT_BUS[8..]);

        let level: UnitDBusLevel = unit_bus.into();
        self.set_bus_level(level);
    }
}

impl WidgetImpl for UnitCreatorWindowImp {}

impl WindowImpl for UnitCreatorWindowImp {
    fn close_request(&self) -> glib::Propagation {
        if let Err(err) = self.save_window_context() {
            error!("Failed to save window state {:?}", err);
        }

        self.parent_close_request();
        glib::Propagation::Proceed
    }
}

impl AdwWindowImpl for UnitCreatorWindowImp {}
