use crate::{
    consts::{
        ACTION_APP_ANALYZE_BLAME, ACTION_APP_CREATE_UNIT, ACTION_APP_DAEMON_RELOAD_BUS,
        ACTION_APP_DISPLAY_UNIT, ACTION_APP_LIST_BOOT, ACTION_APP_PROPERTIES_SELECTOR,
        ACTION_APP_SEARCH_UNITS, ACTION_APP_SYSTEMD_MANAGER,
        ACTION_APP_SYSTEMD_MANAGER_RESET_FAILED, ACTION_FIND_IN_TEXT_OPEN,
        ACTION_PROPERTIES_SELECTOR_GENERAL, ACTION_UNIT_PROPERTIES_DISPLAY, ACTION_WIN_CHANGE_BUS,
        APP_ACTION_PROPERTIES_SELECTOR_GENERAL, APP_ACTION_UNIT_PROPERTIES_DISPLAY,
        WIN_ACTION_SAVE_UNIT_FILE,
    },
    systemd::{data::UnitInfo, journal_data::Boot},
    systemd_gui::{self},
    widget::{
        InterPanelMessage,
        app_window::ToastAction,
        creator::{UnitCreateType, UnitCreatorWindow},
        info_window::InfoWindow,
        journal::list_boots::ListBootsWindow,
        preferences::data::{DbusLevel, KEY_PREF_ORIENTATION_MODE, OrientationMode, PREFERENCES},
        replace_tags,
        signals_dialog::SignalsWindow,
        unit_control_panel::UnitControlPanel,
        unit_list::{UnitChange, UnitCuratedList, UnitListPanel},
        unit_properties_selector::UnitPropertiesSelectorDialog,
    },
};
use adw::subclass::prelude::*;
use base::enums::UnitDBusLevel;
use gettextrs::pgettext;
use glib::{self, VariantTy, closure::IntoClosureReturnValue, types::StaticType, value::ToValue};
use gtk::{
    gio::{self, prelude::*},
    prelude::*,
};
use std::{
    borrow::Cow,
    cell::{Cell, Ref, RefCell, RefMut},
    rc::Rc,
};
use strum::IntoEnumIterator;
use systemd::{errors::SystemdErrors, format2, journal_data::BootCol};
use tracing::{debug, error, info, warn};

const WINDOW_WIDTH: &str = "window-width";
const WINDOW_HEIGHT: &str = "window-height";
const PANED_SEPARATOR_POSITION: &str = "paned-separator-position";
const WINDOW_PANES_ORIENTATION: &str = "window-panes-orientation";
const IS_MAXIMIZED: &str = "is-maximized";
const HORIZONTAL: &str = "horizontal";
const VERTICAL: &str = "vertical";
const DEFAULT_WIDTH: i32 = 1280;
const DEFAULT_HEIGHT: i32 = 720;

#[derive(Default, gtk::CompositeTemplate)]
#[template(resource = "/io/github/plrigaux/sysd-manager/app_window.ui")]
pub struct AppWindowImpl {
    #[template_child]
    header_bar: TemplateChild<adw::HeaderBar>,

    #[template_child]
    pub(super) toast_overlay: TemplateChild<adw::ToastOverlay>,

    #[template_child]
    unit_list_panel: TemplateChild<UnitListPanel>,

    #[template_child]
    unit_control_panel: TemplateChild<UnitControlPanel>,

    #[template_child]
    paned: TemplateChild<gtk::Paned>,

    #[template_child]
    search_toggle_button: TemplateChild<gtk::ToggleButton>,

    #[template_child]
    refresh_unit_list_button: TemplateChild<gtk::Button>,

    #[template_child]
    system_session_dropdown: TemplateChild<gtk::DropDown>,

    #[template_child]
    unit_list_view_menubutton: TemplateChild<gtk::MenuButton>,

    #[template_child]
    app_title: TemplateChild<adw::WindowTitle>,

    #[template_child]
    breakpoint: TemplateChild<adw::Breakpoint>,

    #[template_child]
    menu_button: TemplateChild<gtk::MenuButton>,

    orientation_mode: Cell<OrientationMode>,

    list_boots: RefCell<Option<Vec<Rc<BootCol>>>>,

    pub(super) selected_unit: RefCell<Option<UnitInfo>>,

    pub signals_window: RefCell<Option<SignalsWindow>>,
}

#[glib::object_subclass]
impl ObjectSubclass for AppWindowImpl {
    const NAME: &'static str = "SysdMainAppWindow";
    type Type = super::AppWindow;
    type ParentType = adw::ApplicationWindow;

    fn class_init(klass: &mut Self::Class) {
        // The layout manager determines how child widgets are laid out.
        klass.bind_template();
        klass.bind_template_callbacks();
    }

    fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
        obj.init_template();
    }
}

impl ObjectImpl for AppWindowImpl {
    fn constructed(&self) {
        self.parent_constructed();

        // Load latest window state
        let settings = systemd_gui::new_settings();
        {
            let app_window = self.obj().clone();
            settings.connect_changed(Some(KEY_PREF_ORIENTATION_MODE), move |settings, key| {
                let value = settings.string(key);
                let orientation_mode: OrientationMode = value.into();
                app_window.imp().orientation_mode.set(orientation_mode);
                app_window.imp().set_orientation();
            });
        }
        // self.load_window_size();
        let app_window = self.obj();
        self.unit_control_panel.set_app_window(&app_window);
        self.unit_list_panel
            .register_selection_change(&app_window, &self.refresh_unit_list_button);

        self.setup_dropdown();

        let condition_1 = adw::BreakpointCondition::new_ratio(
            adw::BreakpointConditionRatioType::MinAspectRatio,
            4,
            3,
        );

        let condition_2 = adw::BreakpointCondition::new_ratio(
            adw::BreakpointConditionRatioType::MaxAspectRatio,
            16,
            9,
        );

        let condition = adw::BreakpointCondition::new_and(condition_1, condition_2);

        self.breakpoint.set_condition(Some(&condition));

        {
            let app_window = self.obj().clone();
            self.breakpoint.connect_unapply(move |_breakpoint| {
                debug!("connect_unapply");

                app_window.imp().set_orientation();
            });
        }

        let menu_views = UnitCuratedList::menu_items();

        self.unit_list_view_menubutton
            .set_menu_model(Some(&menu_views));

        settings
            .bind(WINDOW_WIDTH, self.obj().as_ref(), "default-width")
            .mapping(move |variant, _| {
                let width = variant.get::<i32>();

                let w = if let Some(width) = width
                    && width > 0
                {
                    width
                } else {
                    DEFAULT_WIDTH
                };
                Some(w.to_value())
            })
            .build();
        settings
            .bind(WINDOW_HEIGHT, self.obj().as_ref(), "default-height")
            .mapping(move |variant, _| {
                let height = variant.get::<i32>();

                let h = if let Some(height) = height
                    && height > 0
                {
                    height
                } else {
                    DEFAULT_HEIGHT
                };
                Some(h.to_value())
            })
            .build();
        settings
            .bind(IS_MAXIMIZED, self.obj().as_ref(), "maximized")
            .build();
        {
            let win = self.obj().clone();
            settings
                .bind::<gtk::Paned>(PANED_SEPARATOR_POSITION, &self.paned, "position")
                .mapping(move |variant, _| {
                    let pane_position = variant.get::<i32>();

                    let pane_position = if let Some(pane_position) = pane_position
                        && pane_position >= 0
                    {
                        pane_position
                    } else {
                        let (w, h) = win.default_size();
                        let orientation = win.imp().paned.orientation();
                        let w = if w < 0 { DEFAULT_WIDTH } else { w };
                        let h = if h < 0 { DEFAULT_HEIGHT } else { h };
                        if orientation == gtk::Orientation::Horizontal {
                            h / 2
                        } else {
                            w / 2
                        }
                    };

                    Some(pane_position.to_value())
                })
                .build();
        }
        settings
            .bind::<gtk::Paned>(WINDOW_PANES_ORIENTATION, &self.paned, "orientation")
            .mapping(move |variant, _| {
                let window_panes_orientation = variant.get::<String>();

                let window_panes_orientation =
                    if window_panes_orientation.as_deref() == Some(HORIZONTAL) {
                        gtk::Orientation::Horizontal
                    } else {
                        gtk::Orientation::Vertical
                    };

                window_panes_orientation.into_closure_return_value()
            })
            .set_mapping(move |value, _| {
                let orientation = value
                    .get::<gtk::Orientation>()
                    .inspect_err(|err| warn!("Conv error {:?}", err))
                    .unwrap_or(gtk::Orientation::Vertical);

                let window_panes_orientation = if orientation == gtk::Orientation::Horizontal {
                    HORIZONTAL
                } else {
                    VERTICAL
                };
                Some(window_panes_orientation.to_variant())
            })
            .build();

        let main_menu = gio::Menu::new();

        main_menu.append(
            Some(&pgettext("menu", "Analyze Blame")),
            Some(ACTION_APP_ANALYZE_BLAME),
        );

        main_menu.append(
            Some(&pgettext("menu", "List Boots")),
            Some(ACTION_APP_LIST_BOOT),
        );

        main_menu.append(
            Some(&pgettext("menu", "Watch Signals")),
            Some("app.signals"),
        );

        let create_unit_menu = gio::Menu::new();

        create_unit_menu.append(
            //Main menu item
            Some(&pgettext("menu", "Create Service")),
            Some(&format!(
                "{}::{}",
                ACTION_APP_CREATE_UNIT,
                UnitCreateType::Service.code()
            )),
        );

        create_unit_menu.append(
            //Main menu item
            Some(&pgettext("menu", "Create Service & Timer")),
            Some(&format!(
                "{}::{}",
                ACTION_APP_CREATE_UNIT,
                UnitCreateType::ServiceTimer.code()
            )),
        );

        create_unit_menu.append(
            //Main menu item
            Some(&pgettext("menu", "Create Timer")),
            Some(&format!(
                "{}::{}",
                ACTION_APP_CREATE_UNIT,
                UnitCreateType::Timer.code()
            )),
        );

        create_unit_menu.append(
            //Main menu item
            Some(&pgettext("menu", "Create Mount")),
            Some(&format!(
                "{}::{}",
                ACTION_APP_CREATE_UNIT,
                UnitCreateType::Mount.code()
            )),
        );

        //Main menu item
        let item =
            gio::MenuItem::new_submenu(Some(&pgettext("menu", "Create Unit")), &create_unit_menu);

        main_menu.append_item(&item);

        let menu_section = gio::Menu::new();
        //Menu item
        menu_section.append(
            Some(&pgettext("menu", "Systemd Manager")),
            Some(ACTION_APP_SYSTEMD_MANAGER),
        );

        //Main menu item
        let menu_item = gio::MenuItem::new(Some(&pgettext("menu", "Daemon Reload")), None);
        menu_item.set_action_and_target_value(
            Some(ACTION_APP_DAEMON_RELOAD_BUS),
            Some(&255u8.to_variant()),
        );
        menu_section.append_item(&menu_item);

        //Menu item
        menu_section.append(
            //Main menu item
            Some(&pgettext("menu", "Reset all \"failed\" state")),
            Some(ACTION_APP_SYSTEMD_MANAGER_RESET_FAILED),
        );
        main_menu.append_section(None, &menu_section);

        let menu_section = gio::Menu::new();

        menu_section.append(
            //Main menu item
            Some(&pgettext("menu", "Preferences")),
            Some("app.preferences"),
        );

        #[cfg(not(any(feature = "flatpak", feature = "appimage")))]
        menu_section.append(
            //Main menu item
            Some(&pgettext("menu", "Proxy Preferences")),
            Some("app.proxy-management"),
        );

        menu_section.append(
            //Main menu item
            Some(&pgettext("menu", "Keyboard Shortcuts")),
            Some("app.shortcuts"),
        );

        //Main menu item
        menu_section.append(Some(&pgettext("menu", "About")), Some("app.about"));

        main_menu.append_section(None, &menu_section);

        self.menu_button.set_menu_model(Some(&main_menu));
    }
}

#[gtk::template_callbacks]
impl AppWindowImpl {
    fn setup_dropdown(&self) {
        let model = adw::EnumListModel::new(DbusLevel::static_type());

        let empty: [gtk::Expression; 0] = [];
        let expression = gtk::ClosureExpression::new::<String>(
            empty,
            glib::closure!(|s: adw::EnumListItem| {
                let dbus: DbusLevel = s.value().into();
                dbus.label()
            }),
        );

        self.system_session_dropdown
            .set_expression(Some(expression));

        self.system_session_dropdown.set_model(Some(&model));

        {
            let settings = systemd_gui::new_settings();

            let level = PREFERENCES.dbus_level();
            self.system_session_dropdown.set_selected(level as u32);

            self.system_session_dropdown
                .connect_selected_item_notify(move |dropdown| {
                    let idx = dropdown.selected();
                    let level: DbusLevel = idx.into();

                    debug!("System Session Values Selected idx {idx:?} level {level:?}");

                    PREFERENCES.set_and_save_dbus_level(level, &settings);

                    if let Err(err) = dropdown.activate_action(ACTION_WIN_CHANGE_BUS, None) {
                        warn!("call action {ACTION_WIN_CHANGE_BUS} error: {err}");
                    }
                });
        }
    }

    pub fn save_window_context(&self) -> Result<(), glib::BoolError> {
        // Get the size of the window

        let obj = self.obj();
        let (width, height) = obj.default_size();

        // Set the window state in `settings`
        let settings = systemd_gui::new_settings();

        settings.set_int(WINDOW_WIDTH, width)?;
        settings.set_int(WINDOW_HEIGHT, height)?;
        settings.set_boolean(IS_MAXIMIZED, obj.is_maximized())?;

        let separator_position = self.paned.position();
        settings.set_int(PANED_SEPARATOR_POSITION, separator_position)?;

        let window_panes_orientation = if self.paned.orientation() == gtk::Orientation::Horizontal {
            HORIZONTAL
        } else {
            VERTICAL
        };

        settings.set_string(WINDOW_PANES_ORIENTATION, window_panes_orientation)?;

        Ok(())
    }

    #[template_callback]
    fn button_search_toggled(&self, toggle_button: &gtk::ToggleButton) {
        self.unit_list_panel
            .button_search_toggled(toggle_button.is_active());
    }
}

impl AppWindowImpl {
    fn set_orientation(&self) {
        let window_panes_orientation = self.paned.orientation();
        let orientation_mode = self.orientation_mode.get();

        let orientation = match orientation_mode {
            OrientationMode::Automatic => {
                let (width, height) = self.obj().default_size();

                let ratio = height as f32 / width as f32;

                //Enforce the rules
                if ratio >= 3.0 / 4.0 {
                    gtk::Orientation::Vertical
                } else if ratio <= 9.0 / 16.0 {
                    gtk::Orientation::Horizontal
                } else {
                    window_panes_orientation
                }
            }
            OrientationMode::ForceHorizontal => gtk::Orientation::Horizontal,
            OrientationMode::ForceVertical => gtk::Orientation::Vertical,
        };

        self.paned.set_orientation(orientation);
    }

    pub(super) fn selection_change(&self, unit: Option<&UnitInfo>) {
        if let Some(unit) = unit {
            self.app_title.set_subtitle(&unit.primary());
        } else {
            self.app_title.set_subtitle("");
        }

        self.selected_unit.replace(unit.cloned());

        self.unit_control_panel.selection_change(unit);
    }

    pub(super) fn set_unit(&self, unit: Option<&UnitInfo>) -> Option<UnitInfo> {
        self.selection_change(unit);
        self.unit_list_panel.set_unit(unit)
    }

    pub fn set_inter_message(&self, action: &InterPanelMessage) {
        self.unit_control_panel.set_inter_message(action);
        self.unit_list_panel.set_inter_message(action);
    }

    pub(super) fn build_action(&self, application: &adw::Application) {
        let search_toggle_button = self.search_toggle_button.clone();
        let unit_list_panel = self.unit_list_panel.clone();
        let search_units: gio::ActionEntry<adw::Application> =
            gio::ActionEntry::builder(&ACTION_APP_SEARCH_UNITS[4..])
                .activate(move |_, _, _| {
                    if !search_toggle_button.is_active() {
                        search_toggle_button.activate();
                    } else {
                        unit_list_panel.button_search_toggled(true);
                    }
                })
                .build();

        let open_info: gio::ActionEntry<adw::Application> = {
            let unit_control_panel = self.unit_control_panel.clone();
            gio::ActionEntry::builder("open_info")
                .activate(move |_application: &adw::Application, _, _| {
                    unit_control_panel.display_info_page();
                })
                .build()
        };

        let open_dependencies: gio::ActionEntry<adw::Application> = {
            let unit_control_panel = self.unit_control_panel.clone();
            gio::ActionEntry::builder("open_dependencies")
                .activate(move |_application: &adw::Application, _, _| {
                    unit_control_panel.display_dependencies_page();
                })
                .build()
        };

        let open_journal: gio::ActionEntry<adw::Application> = {
            let unit_control_panel = self.unit_control_panel.clone();
            gio::ActionEntry::builder("open_journal")
                .activate(move |_application: &adw::Application, _, _| {
                    unit_control_panel.display_journal_page();
                })
                .build()
        };

        let open_file: gio::ActionEntry<adw::Application> = {
            let unit_control_panel = self.unit_control_panel.clone();
            gio::ActionEntry::builder("open_file")
                .activate(move |_application: &adw::Application, _, _| {
                    unit_control_panel.display_definition_file_page();
                })
                .build()
        };

        let default_state = glib::variant::ToVariant::to_variant(&"auto");
        let orientation_mode: gio::ActionEntry<adw::Application> =
            gio::ActionEntry::builder(KEY_PREF_ORIENTATION_MODE)
                .activate(move |_win: &adw::Application, action, variant| {
                    warn!("action {action:?} variant {variant:?}");
                })
                .parameter_type(Some(VariantTy::STRING))
                .state(default_state)
                .build();

        let list_boots = {
            let app_window = self.obj().clone();

            gio::ActionEntry::builder(&ACTION_APP_LIST_BOOT[4..])
                .activate(move |_, _, _| {
                    let list_boots_window = ListBootsWindow::new(&app_window);
                    //    list_boots_window.set_transient_for(Some(&list_boots_window));
                    list_boots_window.set_modal(false);

                    list_boots_window.present();
                })
                .build()
        };

        let create_unit = {
            let app_window = self.obj().clone();

            gio::ActionEntry::builder(&ACTION_APP_CREATE_UNIT[4..])
                .activate(move |_, _action, variant| {
                    let Some(unit_type) = variant.and_then(|v| v.get::<String>()) else {
                        warn!("Malformed {:?}", variant);
                        return;
                    };

                    let list_boots_window = UnitCreatorWindow::new(&app_window, &unit_type);
                    list_boots_window.set_modal(false);

                    list_boots_window.present();
                })
                .parameter_type(Some(VariantTy::STRING))
                .build()
        };

        let properties_selector = {
            let app_window = self.obj().clone();
            let unit_list_panel = self.unit_list_panel.clone();
            gio::ActionEntry::builder(&ACTION_APP_PROPERTIES_SELECTOR[4..])
                .activate(move |_, _action, variant| {
                    let column_id = variant.map(|v| v.get::<String>().unwrap());
                    let dialog = UnitPropertiesSelectorDialog::new(&unit_list_panel, column_id);
                    dialog.set_transient_for(Some(&app_window));
                    //dialog.set_modal(true);
                    dialog.present();
                })
                .parameter_type(Some(VariantTy::STRING))
                .build()
        };

        let properties_selector_general = {
            let app_window = self.obj().clone();
            let unit_list_panel = self.unit_list_panel.clone();
            gio::ActionEntry::builder(ACTION_PROPERTIES_SELECTOR_GENERAL)
                .activate(move |_, _action, variant| {
                    let column_id = variant.map(|v| v.get::<String>().unwrap());
                    let dialog = UnitPropertiesSelectorDialog::new(&unit_list_panel, column_id);
                    dialog.set_transient_for(Some(&app_window));
                    //dialog.set_modal(true);
                    dialog.present();
                })
                .build()
        };

        let print_debug = {
            let unit_list_panel = self.unit_list_panel.clone();
            gio::ActionEntry::builder("debug")
                .activate(move |_, _action, _variant| {
                    unit_list_panel.print_scroll_adj_logs();
                })
                .build()
        };

        let display_unit_properties = {
            let app_window = self.obj().clone();

            gio::ActionEntry::builder(ACTION_UNIT_PROPERTIES_DISPLAY)
                .activate(move |_, _action, _variant| {
                    let Some(selected_unit) = app_window.selected_unit() else {
                        warn!("Can't display unit properties, No unit selected");
                        return;
                    };

                    info!(
                        "Displaying unit properties for {:?}",
                        selected_unit.primary()
                    );

                    let unit_properties = InfoWindow::new(Some(&selected_unit));

                    unit_properties.set_transient_for(Some(&app_window));
                    //dialog.set_modal(true);
                    unit_properties.present();
                })
                .build()
        };

        let display_unit = {
            let app_window = self.obj().clone();

            gio::ActionEntry::builder(&ACTION_APP_DISPLAY_UNIT[4..])
                .activate(move |_, _action, variant| {
                    debug!("variant {:?}", variant);

                    let Some(params) = variant.and_then(|v| v.get::<Vec<String>>()) else {
                        warn!("Malformed {:?}", variant);
                        return;
                    };

                    let Some(unit_name) = params.first() else {
                        warn!("Malformed {:?}", variant);
                        return;
                    };

                    let Some(level) = params.get(1) else {
                        warn!("Malformed {:?}", params);
                        return;
                    };

                    let unit = UnitInfo::from_unit_key(unit_name, level.into());

                    app_window.set_unit(Some(&unit));
                })
                .parameter_type(Some(VariantTy::STRING_ARRAY))
                .build()
        };

        const ACTION_APP_QUIT: &str = "app.quit";

        let quit = gio::ActionEntry::builder(&ACTION_APP_QUIT[4..])
            .activate(move |app: &adw::Application, _, _| app.quit())
            .build();

        application.add_action_entries([
            search_units,
            open_info,
            open_dependencies,
            open_journal,
            open_file,
            orientation_mode,
            list_boots,
            properties_selector,
            properties_selector_general,
            print_debug,
            display_unit_properties,
            create_unit,
            quit,
            display_unit,
        ]);

        application.set_accels_for_action(ACTION_APP_SEARCH_UNITS, &["<Ctrl>f"]);
        application.set_accels_for_action("app.open_info", &["<Ctrl>t"]);
        application.set_accels_for_action("app.open_dependencies", &["<Ctrl>d"]);
        application.set_accels_for_action("app.open_journal", &["<Ctrl>j"]);
        application.set_accels_for_action("app.open_file", &["<Ctrl>u"]);
        application.set_accels_for_action("win.unit_list_filter_blank", &["<Ctrl><Alt>f"]);
        application.set_accels_for_action(ACTION_APP_LIST_BOOT, &["<Ctrl>b"]);
        application.set_accels_for_action(ACTION_APP_ANALYZE_BLAME, &["<Ctrl>m"]);
        application.set_accels_for_action("app.signals", &["<Ctrl>g"]);
        application.set_accels_for_action(APP_ACTION_PROPERTIES_SELECTOR_GENERAL, &["<Ctrl>l"]);
        application.set_accels_for_action(ACTION_APP_QUIT, &["<Ctrl>q"]);
        application.set_accels_for_action("app.debug", &["<Ctrl>1"]);
        application.set_accels_for_action(APP_ACTION_UNIT_PROPERTIES_DISPLAY, &["<Ctrl>p"]);
        application.set_accels_for_action(WIN_ACTION_SAVE_UNIT_FILE, &["<Ctrl>s"]);
        application.set_accels_for_action(
            &format!("{ACTION_APP_DAEMON_RELOAD_BUS}(byte 255)"),
            &["<Ctrl>r"],
        );
        application.set_accels_for_action(ACTION_FIND_IN_TEXT_OPEN, &["<Shift><Ctrl>f"]);
        application.set_accels_for_action(
            &format!("{}::{}", ACTION_APP_CREATE_UNIT, "any"),
            &["<Shift><Ctrl>c"],
        );
        application.set_accels_for_action("win.close", &["<Ctrl>w"]);

        for ui in UnitCuratedList::iter() {
            application.set_accels_for_action(&ui.detailed_action(), &ui.win_accels());
        }
    }

    pub fn overlay(&self) -> &adw::ToastOverlay {
        &self.toast_overlay
    }

    pub(super) fn add_toast_message_error(
        &self,
        message: &str,
        use_markup: bool,
        error: &SystemdErrors,
    ) {
        let action = Self::check_proxy_action(error);
        self.add_toast_message(message, use_markup, action);
    }

    fn check_proxy_action<'a>(err: &SystemdErrors) -> Option<ToastAction<'a>> {
        match err {
            SystemdErrors::ProxyUnknown(proxy_unit_name) => {
                let level = UnitDBusLevel::System.as_str();
                let target_value = [proxy_unit_name, level];
                let button_label = pgettext("toast", "Check Proxy");
                Some(ToastAction::new_t(
                    ACTION_APP_DISPLAY_UNIT,
                    button_label,
                    target_value.to_variant(),
                ))
            }
            _ => None,
        }
    }

    pub(super) fn add_toast_message(
        &self,
        message: &str,
        use_markup: bool,
        action: Option<ToastAction>,
    ) {
        let msg = if use_markup {
            replace_tags(message)
        } else {
            Cow::from(message)
        };

        let attributes = pango::AttrList::new();
        let attr_weight = pango::AttrInt::new_weight(pango::Weight::Bold);
        let attr_line = pango::AttrFloat::new_line_height(1.5);
        attributes.insert(attr_weight);
        attributes.insert(attr_line);

        let label = gtk::Label::builder()
            .label(msg)
            .attributes(&attributes)
            .use_markup(use_markup)
            .single_line_mode(false)
            .justify(gtk::Justification::Center)
            .build();

        let toast = adw::Toast::builder().custom_title(&label).build();

        if let Some(action) = action {
            info!(
                "Toast action {:?} target_value {:?}",
                action.action_name, action.target_value
            );
            toast.set_action_name(Some(action.action_name));
            toast.set_action_target_value(action.target_value.as_ref());
            toast.set_button_label(Some(&action.button_label));
        }

        self.toast_overlay.add_toast(toast)
    }

    pub fn update_list_boots(&self, boots: Vec<Boot>) {
        let mut new_boots = Vec::with_capacity(boots.len());
        let total = boots.len() as i32;
        for (index, boot) in boots.into_iter().enumerate() {
            let index = -(index as i32);
            let col = BootCol::new(boot, index, total);
            new_boots.push(Rc::new(col));
        }

        self.list_boots.replace(Some(new_boots));
    }

    pub fn cached_list_boots(&self) -> Ref<'_, Option<Vec<Rc<BootCol>>>> {
        self.list_boots.borrow()
    }

    pub fn cached_list_boots_mut(&self) -> RefMut<'_, Option<Vec<Rc<BootCol>>>> {
        self.list_boots.borrow_mut()
    }

    pub(super) fn get_control_panel(&self) -> &UnitControlPanel {
        &self.unit_control_panel
    }

    pub(super) fn add_one_unit(&self, unit: &UnitInfo, change: UnitChange) {
        self.unit_list_panel.add_one_unit(unit, change);
    }

    pub(super) fn reset_failed(&self, simple_action: gio::SimpleAction, dbus_level: UnitDBusLevel) {
        let this = self.obj().clone();
        glib::spawn_future_local(async move {
            simple_action.set_enabled(false);

            match systemd::runtime()
                .block_on(async move { systemd::reset_failed(dbus_level).await })
            {
                Ok(_) => {
                    info!("Reset all units <b>failed</b> state {:?}", dbus_level);
                    let instance_level = dbus_level.message();

                    let instance_level = format!("<b>{}</b>", instance_level);
                    let msg = format2!(
                        "Reset all units <b>failed</b> state at {} level",
                        instance_level
                    );
                    this.imp().add_toast(&msg);
                }
                Err(e) => {
                    error!("Reset Failed call failed! {e:?}");

                    let msg = format2!(
                        pgettext(
                            "toast",
                            "Reset all units <b>failed</b> state, failed!\nReason: <red>{}</red>."
                        ),
                        e.human_error_type(),
                    );

                    this.imp().add_toast(&msg);
                }
            }
            simple_action.set_enabled(true);
        });
    }

    fn add_toast(&self, toast_msg: &str) {
        self.add_toast_message(toast_msg, true, None);
    }
}

impl WidgetImpl for AppWindowImpl {}
impl WindowImpl for AppWindowImpl {
    // Save window state right before the window will be closed
    fn close_request(&self) -> glib::Propagation {
        #[cfg(not(any(feature = "flatpak", feature = "appimage")))]
        if let Err(err) = systemd::runtime().block_on(systemd::shut_down_sysd_proxy()) {
            warn!("Closing Proxy Error {err:?}");
        }
        // Save window size
        debug!("Close window");

        self.unit_list_panel.save_column_config();

        self.unit_list_panel.on_close_request();

        self.parent_close_request();
        // Allow to invoke other event handlers
        glib::Propagation::Proceed
    }
}

impl AdwApplicationWindowImpl for AppWindowImpl {}
impl ApplicationWindowImpl for AppWindowImpl {}

#[cfg(test)]
mod tests {
    use crate::widget::toast_regex;

    #[test]
    fn test_reg_ex1() {
        let r = toast_regex();

        let test_str = "asdf <unit>unit.serv</unit> ok";

        for capt in r.captures_iter(test_str) {
            println!("capture: {capt:#?}")
        }
    }

    #[test]
    fn test_reg_ex2() {
        let r = toast_regex();

        let test_str = [
            "asdf <unit arg=\"test\">unit.serv</unit> ok",
            "Clean unit <unit>tiny_daemon.service</unit> with parameters <b>cache</b> and <b>configuration</b> failed",
        ];

        for test in test_str {
            for capt in r.captures_iter(test) {
                println!("capture: {capt:#?}")
            }
        }
    }
}
