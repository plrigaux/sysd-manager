mod column_factories;
#[macro_use]
mod construct;
mod favorites;
pub mod pop_menu;

use super::tracking_utils::*;
use crate::{
    consts::{
        ACTION_UNIT_LIST_FILTER, ACTION_UNIT_LIST_FILTER_CLEAR, ACTION_WIN_CHANGE_BUS,
        ACTION_WIN_FAVORITE_SET, ACTION_WIN_FAVORITE_TOGGLE, ACTION_WIN_HIDE_UNIT_COL,
        ACTION_WIN_KEY_PREF_UNIT_LIST_ACTIVE_STAUTUS_AS_ICON, ACTION_WIN_REFRESH_POP_MENU,
        ACTION_WIN_REFRESH_UNIT_LIST, ACTION_WIN_RESET_ALL_COLUMNS, ALL_FILTER_KEY, FILTER_MARK,
        KEY_PREF_UNIT_LIST_DISPLAY_SUMMARY, WIN_ACTION_INCLUDE_UNIT_FILES,
    },
    systemd::{
        ListUnitResponse,
        data::{UnitInfo, UnitPropertySetter},
        enums::{LoadState, UnitFileStatus, UnitType},
        socket_unit::SocketUnitInfo,
    },
    systemd_gui, upgrade,
    widget::{
        InterPanelMessage,
        app_window::AppWindow,
        preferences::data::{
            DbusLevel, KEY_PREF_CASE_INSENSITIVE_DEFAULT, KEY_PREF_LIST_PRESERVE_FILTERS,
            KEY_PREF_UNIT_LIST_DISPLAY_COLORS, PREFERENCES,
        },
        unit_list::{
            COL_ID_UNIT, MEDIUM_THRESHOLD, UnitChange, UnitCuratedList, UnitListPanel,
            column::SysdColumn,
            filter::{
                UnitListFilterWindow, custom_bool, custom_num, custom_str, filter_active_state,
                filter_bus_level, filter_enable_status, filter_load_state, filter_preset,
                filter_sub_state, filter_unit_description, filter_unit_name, filter_unit_type,
                unit_prop_filter::{
                    self, FilterBool, FilterElement, FilterNum, FilterText, UnitPropertyAssessor,
                    UnitPropertyFilter, UnitPropertyFilterType, save_filter,
                },
            },
            get_clean_col_title,
            imp::{column_factories::get_factory_by_id, favorites::save_favorites},
            search_controls::UnitListSearchControls,
        },
        unit_properties_selector::{
            data_selection::UnitPropertySelection,
            save::{self},
        },
    },
};
use adw::prelude::BreakpointBinExt;
use base::enums::UnitDBusLevel;
use gettextrs::pgettext;
use gtk::{
    Adjustment, TemplateChild,
    gio::{self, glib::VariantTy},
    glib::{self, Properties, WeakRef},
    prelude::*,
    subclass::{
        box_::BoxImpl,
        prelude::*,
        widget::{
            CompositeTemplateCallbacksClass, CompositeTemplateClass,
            CompositeTemplateInitializingExt, WidgetImpl,
        },
    },
};
use indexmap::IndexMap;
use std::{
    cell::{Cell, OnceCell, Ref, RefCell, RefMut},
    collections::{HashMap, HashSet, hash_map},
    rc::Rc,
    sync::OnceLock,
    time::{Duration, SystemTime},
};
use systemd::{
    SystemdSignal,
    data::{self, ListedUnitFile},
    format2, init_signal_watcher, runtime,
};
use tokio::{
    sync::{broadcast::Receiver, mpsc},
    task::AbortHandle,
};
use tokio_stream::StreamExt;
use tracing::{debug, error, info, trace, warn};

static SOCKET_LISTEN_QUARK: OnceLock<glib::Quark> = OnceLock::new();
static PATH_QUARK: OnceLock<glib::Quark> = OnceLock::new();
const FILTER_SAVING_DELAY_SECS: u64 = 5;
const SELECT_LIST_VIEW: &str = "selected-list-view";
const VIEW_PAGE_UNIT_LIST: &str = "unit_list";
const VIEW_PAGE_RESTRICTIVE_FILTER: &str = "restrictive_filter";
const VIEW_PAGE_SPINNER: &str = "spinner";
const VIEW_PAGE_ERROR: &str = "error";

type UnitPropertyFiltersContainer =
    RefCell<IndexMap<String, Rc<RefCell<Box<dyn UnitPropertyFilter>>>>>;
type AppliedUnitPropertyFilters = OnceCell<Rc<RefCell<Vec<Box<dyn UnitPropertyAssessor>>>>>;

#[derive(Default, Debug, Clone, Copy, PartialEq)]
enum SummaryWidth {
    #[default]
    Long,
    Medium,
    Short,
}

#[derive(Default, gtk::CompositeTemplate, Properties)]
#[template(resource = "/io/github/plrigaux/sysd-manager/unit_list_panel.ui")]
#[properties(wrapper_type = super::UnitListPanel)]
pub struct UnitListPanelImp {
    list_store: OnceCell<gio::ListStore>,

    tracker: RefCell<UnitTracker>,

    favorites: RefCell<HashMap<UnitKey, Option<UnitInfo>>>,

    unit_list_sort_list_model: RefCell<gtk::SortListModel>,

    units_browser: OnceCell<gtk::ColumnView>,

    single_selection: OnceCell<gtk::SingleSelection>,

    #[template_child]
    search_bar: TemplateChild<gtk::SearchBar>,

    filter_list_model: OnceCell<gtk::FilterListModel>,

    #[template_child]
    panel_stack: TemplateChild<adw::ViewStack>,

    #[template_child]
    scrolled_window: TemplateChild<gtk::ScrolledWindow>,

    #[template_child]
    summary: TemplateChild<gtk::Box>,

    #[template_child]
    unit_file_count_label: TemplateChild<gtk::Label>,

    #[template_child]
    unit_loaded_count_label: TemplateChild<gtk::Label>,

    #[template_child]
    breakpoint_bin: TemplateChild<adw::BreakpointBin>,

    #[template_child]
    unit_filtered_count_label: TemplateChild<gtk::Label>,

    // #[property(get, set=Self::set_unit_files_count)]
    unit_files_count: Cell<u32>,

    // #[property(get, set=Self::set_loaded_units_count)]
    unit_loaded_count: Cell<u32>,

    #[property(get=Self::unit_filter_count, set=Self::set_unit_filter_count, name="unit-filtered-count", type=u32)]
    //    unit_filtered_count: Cell<u32>,
    #[property(get, set=Self::set_case_insensitive_default)]
    case_insensitive_default: Cell<bool>,

    #[property(get, set=Self::set_list_preserve_filter)]
    list_preserve_filters: Cell<bool>,

    #[property(get, set, default)]
    selected_list_view: Cell<UnitCuratedList>,

    #[property(get, set)]
    include_unit_files: Cell<bool>,

    search_controls: OnceCell<UnitListSearchControls>,

    refresh_unit_list_button: WeakRef<gtk::Button>,

    unit: RefCell<Option<UnitInfo>>,

    // pub force_selected_index: Cell<Option<u32>>,
    #[property(name = "display-color", get, set)]
    pub display_color: Cell<bool>,

    pub unit_property_filters: UnitPropertyFiltersContainer,

    pub applied_unit_property_filters: AppliedUnitPropertyFilters,

    app_window: OnceCell<AppWindow>,

    current_column_view_column_definition_list: RefCell<IndexMap<String, UnitPropertySelection>>,

    default_column_view_column_definition_list: OnceCell<IndexMap<String, UnitPropertySelection>>,

    abort_handles: RefCell<Vec<AbortHandle>>,
    pop_menu: OnceCell<pop_menu::UnitPopMenu>,

    dbus_level: Cell<DbusLevel>,

    filter_write_time: Cell<Option<SystemTime>>,

    summary_width: Cell<SummaryWidth>,
}

macro_rules! update_search_entry {
    ($self:expr, $id:expr, $update_widget:expr, $text:expr) => {{
        if $update_widget && $id == COL_ID_UNIT {
            $self.search_entry_set_text($text);
        }
    }};
}

macro_rules! single_selection {
    ($self:expr) => {
        $self.single_selection.get().unwrap()
    };
}

macro_rules! units_browser {
    ($self:expr) => {
        $self.units_browser.get().unwrap()
    };
}

#[gtk::template_callbacks]
impl UnitListPanelImp {
    #[template_callback]
    fn sections_changed(&self, position: u32) {
        info!("sections_changed {position}");
    }

    #[template_callback]
    fn legend_button_clicked(&self, _button: gtk::Button) {
        self.summary.set_visible(false);
    }
}

impl UnitListPanelImp {
    fn list_store(&self) -> &gio::ListStore {
        self.list_store.get_or_init(gio::ListStore::new::<UnitInfo>)
    }

    pub(super) fn register_selection_change(
        &self,
        app_window: &AppWindow,
        refresh_unit_list_button: &gtk::Button,
    ) {
        self.app_window
            .set(app_window.clone())
            .expect("app_window set once");

        let app_window_clone = app_window.clone();
        let unit_list = self.obj().clone();

        single_selection!(self).connect_selected_item_notify(move |single_selection| {
            info!(
                "connect_selected_notify idx {}",
                single_selection.selected()
            );

            let Some(object) = single_selection.selected_item() else {
                warn!("No unit selected");
                return;
            };

            let Some(unit) = object.downcast_ref::<UnitInfo>() else {
                error!("Object.downcast::<UnitInfo>");
                return;
            };

            info!("Selection changed, new unit {}", unit.primary());

            unit_list.imp().set_unit_internal(unit);
            app_window_clone.selection_change(Some(unit));
        }); // FOR THE SEARCH

        self.refresh_unit_list_button
            .set(Some(refresh_unit_list_button));

        let action_entry = {
            let units_browser = units_browser!(self).clone();
            gio::ActionEntry::builder(&ACTION_WIN_HIDE_UNIT_COL[4..])
                .activate(move |_application: &AppWindow, _b, target_value| {
                    if let Some(value) = target_value {
                        let key = Some(value.get::<String>().expect("variant always be String"));

                        let columns_list_model = units_browser.columns();

                        if let Some(cur_column) = columns_list_model
                            .iter::<gtk::ColumnViewColumn>()
                            .filter_map(|item| item.ok())
                            .find(|col| col.id().map(|s| s.to_string()) == key)
                        {
                            cur_column.set_visible(false);
                        }
                    }
                })
                .parameter_type(Some(VariantTy::STRING))
                .build()
        };

        let reset_all_columns = {
            let unit_list_panel = self.obj().clone();
            gio::ActionEntry::builder(&ACTION_WIN_RESET_ALL_COLUMNS[4..])
                .activate(move |_application: &AppWindow, _, _| {
                    let panel = unit_list_panel.imp();
                    panel.reset_all_columns();
                })
                .build()
        };

        let list_filter_action_entry = {
            let unit_list_panel = self.obj().clone();
            gio::ActionEntry::builder(ACTION_UNIT_LIST_FILTER)
                .activate(move |_application: &AppWindow, _b, target_value| {
                    let column_id = target_value
                        .map(|var| var.get::<String>().expect("variant always be String"));
                    debug!("Filter list, col {column_id:?}");

                    let filter_win = UnitListFilterWindow::new(column_id, &unit_list_panel);
                    filter_win.construct_filter_dialog();
                    filter_win.present();
                })
                .parameter_type(Some(VariantTy::STRING))
                .build()
        };

        let list_filter_action_entry_blank = {
            let unit_list_panel = self.obj().clone();
            gio::ActionEntry::builder("unit_list_filter_blank")
                .activate(move |_application: &AppWindow, _b, _target_value| {
                    let filter_win = UnitListFilterWindow::new(None, &unit_list_panel);
                    filter_win.construct_filter_dialog();
                    filter_win.present();
                })
                .build()
        };

        let list_filter_clear_action_entry = {
            let unit_list_panel = self.obj().clone();
            gio::ActionEntry::builder(ACTION_UNIT_LIST_FILTER_CLEAR)
                .activate(move |_application: &AppWindow, _b, target_value| {
                    if let Some(v) = target_value
                        && let Some(filter_key) = v.get::<String>()
                    {
                        unit_list_panel.imp().clear_filters(&filter_key);
                    }
                })
                .parameter_type(Some(VariantTy::STRING))
                .build()
        };

        let refresh_unit_list = {
            let unit_list_panel = self.obj().clone();
            gio::ActionEntry::builder(&ACTION_WIN_REFRESH_UNIT_LIST[4..])
                .activate(move |_application: &AppWindow, _, _| {
                    info!("Action refresh called");

                    unit_list_panel.imp().fill_store(None);
                })
                .build()
        };

        let change_bus = {
            let unit_list_panel = self.obj().clone();
            gio::ActionEntry::builder(&ACTION_WIN_CHANGE_BUS[4..])
                .activate(move |_application: &AppWindow, _, _| {
                    info!("Action Change Bus & refresh called",);
                    unit_list_panel.imp().save_config();
                    unit_list_panel
                        .imp()
                        .dbus_level
                        .set(PREFERENCES.dbus_level());
                    unit_list_panel.imp().fill_store(None);
                })
                .build()
        };

        let refresh_pop_menu = {
            let unit_list_panel = self.obj().clone();
            gio::ActionEntry::builder(&ACTION_WIN_REFRESH_POP_MENU[4..])
                .activate(move |_application: &AppWindow, _, _| {
                    debug!("Action refresh pop menu called");
                    let Some(pop_menu) = unit_list_panel.imp().pop_menu.get() else {
                        error!("No Pop Menu");
                        return;
                    };
                    pop_menu.refresh_buttons_style();
                })
                .build()
        };

        let set_favorite = {
            let unit_list_panel = self.obj().clone();
            gio::ActionEntry::builder(&ACTION_WIN_FAVORITE_TOGGLE[4..])
                .activate(move |_application: &AppWindow, _, _| {
                    info!("Action Toggle Favorite");
                    unit_list_panel.imp().toggle_unit_favorite();
                })
                .build()
        };

        app_window.add_action_entries([
            action_entry,
            list_filter_action_entry,
            list_filter_action_entry_blank,
            list_filter_clear_action_entry,
            refresh_unit_list,
            change_bus,
            refresh_pop_menu,
            set_favorite,
            reset_all_columns,
        ]);

        let settings = systemd_gui::new_settings();

        let action = settings.create_action(UnitCuratedList::base_action());
        app_window.add_action(&action);

        let unit_list_panel = self.obj().clone();
        let unit_list_panel2 = self.obj().clone();

        settings
            .bind::<UnitListPanel>(
                UnitCuratedList::base_action(),
                &self.obj(),
                SELECT_LIST_VIEW,
            )
            .mapping(move |variant, _| {
                let unit_list_view: UnitCuratedList = variant.into();
                unit_list_panel.imp().fill_store(Some(unit_list_view));
                Some(unit_list_view.to_value())
            })
            .set_mapping(move |value, _| {
                let unit_list_view = value
                    .get::<UnitCuratedList>()
                    .inspect_err(|err| warn!("Conv error {:?}", err))
                    .unwrap_or(UnitCuratedList::Defaut);
                unit_list_panel2.imp().fill_store(Some(unit_list_view));
                Some(unit_list_view.id().to_variant())
            })
            .build();

        let action = settings.create_action(&WIN_ACTION_INCLUDE_UNIT_FILES[4..]);
        let unit_list_panel = self.obj().clone();
        action.connect_state_notify(move |_| {
            let view = unit_list_panel.selected_list_view();
            info!("include unit file {:?}", view);
            if matches!(
                view,
                UnitCuratedList::Timers
                    | UnitCuratedList::Path
                    | UnitCuratedList::Automount
                    | UnitCuratedList::Sockets
                    | UnitCuratedList::Services
            ) {
                let unit_list_panel = unit_list_panel.imp().downgrade();
                glib::spawn_future_local(async move {
                    let this = upgrade!(unit_list_panel);
                    this.fill_store(None);
                });
            }
        });
        app_window.add_action(&action);

        settings
            .bind::<UnitListPanel>(
                &WIN_ACTION_INCLUDE_UNIT_FILES[4..],
                &self.obj(),
                &WIN_ACTION_INCLUDE_UNIT_FILES[4..],
            )
            .build();

        let action = settings.create_action(&KEY_PREF_UNIT_LIST_DISPLAY_SUMMARY[4..]);
        app_window.add_action(&action);

        let action =
            settings.create_action(&ACTION_WIN_KEY_PREF_UNIT_LIST_ACTIVE_STAUTUS_AS_ICON[4..]);
        app_window.add_action(&action);

        let unit_list_panel = self.obj().clone();
        action.connect_state_notify(move |_a| {
            //find the column
            if let Some(col_active) = unit_list_panel
                .imp()
                .current_columns_mut()
                .get(SysdColumn::Active.id())
            {
                let display_color = unit_list_panel.display_color();
                let factory = get_factory_by_id(&SysdColumn::Active, display_color);
                col_active.column().set_factory(factory.as_ref());
            }
        });

        if self.list_preserve_filters.get() {
            let unit_list_panel = self.obj().clone();
            glib::spawn_future_local(async move {
                let filters = unit_prop_filter::load_filters(&unit_list_panel);
                let search_bar_open = !filters.is_empty();
                unit_list_panel.imp().unit_property_filters.replace(filters);
                unit_list_panel.imp().button_search_toggled(search_bar_open);
            });
        }

        let units_browser = units_browser!(self);

        let pop = pop_menu::UnitPopMenu::new(
            units_browser,
            &self.obj(),
            self.single_selection(),
            app_window.get_control_panel(),
        );
        let _ = self.pop_menu.set(pop);
    }

    fn set_list_preserve_filter(&self, value: bool) {
        self.list_preserve_filters.set(value);
        self.saving_filter(false);
    }

    fn generate_column_list(&self) -> Vec<gtk::ColumnViewColumn> {
        let list_model: gio::ListModel = units_browser!(self).columns();

        let mut col_list = Vec::with_capacity(list_model.n_items() as usize);

        for column_view_column in list_model
            .iter::<gtk::ColumnViewColumn>()
            .filter_map(|item| {
                item.inspect_err(|err| error!("Expect gtk::ColumnViewColumn> {err:?}"))
                    .ok()
            })
        {
            col_list.push(column_view_column);
        }
        col_list
    }

    fn fill_store(&self, new_view: Option<UnitCuratedList>) {
        if let Some(new_view) = new_view {
            self.save_config();

            self.obj().set_selected_list_view(new_view);
        }

        let cols = self.construct_column_view();

        self.set_new_columns(cols, false, true);

        self.fill_browser();
    }

    fn construct_column_view(&self) -> IndexMap<String, UnitPropertySelection> {
        let view = self.selected_list_view.get();
        info!("Selected Browser View : {:?}", view);

        let id = self.generate_view_config_id();
        construct::construct_column_view(
            self.display_color.get(),
            view,
            self.include_unit_files.get(),
            id,
        )
    }

    fn fill_browser(&self) {
        // let main_unit_map_rc = self.units_map.clone();
        let unit_list = self.downgrade();
        let dbus_level = PREFERENCES.dbus_level();

        //Rem sorting before adding lot of items for performance reasons
        self.unit_list_sort_list_model
            .borrow()
            .set_sorter(None::<&gtk::Sorter>);

        self.aborts_handles();

        glib::spawn_future_local(async move {
            let this = upgrade!(unit_list);
            let refresh_unit_list_button = upgrade!(this.refresh_unit_list_button);
            refresh_unit_list_button.set_sensitive(false);
            this.panel_stack.set_visible_child_name(VIEW_PAGE_SPINNER);

            let Ok(mut retrieved_units) = this.retrieve_unit_list(dbus_level).await else {
                this.panel_stack.set_visible_child_name(VIEW_PAGE_ERROR);
                return;
            };

            retrieved_units.sort();
            let (loaded_count, file_count) = retrieved_units.iter().fold((0, 0), |a, b| {
                let l = b.r_len();
                (a.0 + l.0, a.1 + l.1)
            });

            this.set_loaded_units_count(loaded_count as u32);
            this.set_unit_files_count(file_count as u32);
            let list_store = this.list_store();
            let n_items = list_store.n_items();
            list_store.remove_all();

            let total = retrieved_units.iter().fold(0, |acc, i| acc + i.t_len());

            let mut tracker = UnitTracker::with_capacity(total);

            let mut did_loaded = false;
            for retrieve_type in retrieved_units.into_iter() {
                let flags = retrieve_type.update_flags();
                match retrieve_type {
                    ListUnitResponse::Loaded(level, lunits) => {
                        for loaded_unit in lunits.into_iter() {
                            let key = UnitKey::new_string_flags(
                                level,
                                loaded_unit.primary_unit_name.clone(),
                                flags,
                            );
                            let unit = UnitInfo::from_listed_unit(loaded_unit, level);
                            add_unit_async(list_store, &unit, &mut tracker, key).await;
                        }
                        did_loaded = true;
                    }
                    ListUnitResponse::File(level, items) => {
                        if did_loaded {
                            for unit_file in items {
                                let unit_name = unit_file.unit_primary_name();
                                let key = UnitKeyRef::new(level, unit_name);
                                if let Some((key, unit)) =
                                    tracker.get_key_value(&key as &dyn UnitKeyInterface)
                                {
                                    update_unit(list_store, flags, unit_file, key, unit).await;
                                } else {
                                    let key = key.key_owned(flags);
                                    let unit = UnitInfo::from_unit_file(unit_file, level);
                                    add_unit_async(list_store, &unit, &mut tracker, key).await;
                                }
                            }
                        } else {
                            for unit_file in items {
                                let key = UnitKeyRef::new(level, unit_file.unit_primary_name());
                                let key = key.key_owned(flags);
                                let unit = UnitInfo::from_unit_file(unit_file, level);
                                add_unit_async(list_store, &unit, &mut tracker, key).await;
                            }
                        }
                        did_loaded = false
                    }
                };
            }

            //To diplay the "Dead" favorite units
            if this.selected_list_view.get() == UnitCuratedList::Favorites {
                let favorites = this.favorites.borrow();
                for key in favorites.keys() {
                    if !tracker.contains_key(key) {
                        let unit = UnitInfo::from_unit_key(key.unit_names(), key.level());
                        add_unit(list_store, &unit, &mut tracker, key.clone());
                    }
                }
            }

            this.tracker.replace(tracker);

            // The sort function needs to be the same of the  first column sorter
            // let sort_func = column_sorter_lambda!(primary, dbus_level);

            // list_store.sort(sort_func);

            info!("Unit list refreshed! list size {}", list_store.n_items());

            let mut force_selected_index = gtk::INVALID_LIST_POSITION;

            //Force the factory to display data by setting the factory after the value set (no data binding)
            {
                let display_color = this.display_color.get();
                let units_browser = units_browser!(this);
                let current_property_list =
                    this.current_column_view_column_definition_list.borrow();
                for column in units_browser
                    .columns()
                    .iter::<gtk::ColumnViewColumn>()
                    .filter_map(|item| item.ok())
                {
                    if let Some(id) = column.id() {
                        let prop_type = current_property_list.get_key_value(id.as_str());

                        if let Some((_, p)) = prop_type {
                            construct::set_column_factory_and_sorter(
                                &column,
                                display_color,
                                &p.sysd_column(),
                            );
                        }
                    }
                }
                this.set_sorter();
            }

            //Handle unit selection
            let selected_unit = this.selected_unit();
            if let Some(selected_unit) = selected_unit {
                let selected_unit_name = selected_unit.primary();

                debug!(
                    "LS items-n {} name {}",
                    list_store.n_items(),
                    selected_unit_name
                );

                let single_selection = single_selection!(this);
                for position in 0..single_selection.n_items() {
                    let object = single_selection.item(position);
                    let Some(unit) = object.and_downcast_ref::<UnitInfo>() else {
                        error!("item {position} not UnitInfo");
                        break;
                    };

                    if selected_unit_name == unit.primary() {
                        force_selected_index = position;
                        break;
                    }
                }
            }

            //cause no scrollwindow v adjustment
            if n_items > 0 {
                this.focus_on_row(force_selected_index);
            }
            // panel_stack.set_visible_child_name(UNIT_LIST_VIEW_PAGE);

            this.fetch_custom_unit_properties().await;
        });
    }

    pub(super) fn button_search_toggled(&self, toggle_button_is_active: bool) {
        self.search_bar.set_search_mode(toggle_button_is_active);

        if toggle_button_is_active {
            let Some(s_controls) = self.search_controls.get() else {
                error!("search_controls not initialized");
                return;
            };
            s_controls.grab_focus_on_search_entry();

            let applied_assessors = self.applied_assessors();
            let applied_assessors = applied_assessors.borrow();

            //TODO report a bug because the adw::ButtonContent doesn't hinerit it's parent
            //sensitivity when hidden
            s_controls.set_filter_is_set(!applied_assessors.is_empty());
        }
    }

    pub fn set_unit_internal(&self, unit: &UnitInfo) {
        let _ = self.unit.replace(Some(unit.clone()));
        self.set_unit_favorite(Some(unit));
    }

    pub fn set_unit(&self, unit: Option<&UnitInfo>) -> Option<UnitInfo> {
        let Some(unit) = unit else {
            self.unit.replace(None);
            self.set_unit_favorite(None);
            self.single_selection()
                .set_selected(gtk::INVALID_LIST_POSITION);
            return None;
        };

        self.set_unit_favorite(Some(unit));

        //FIXME update the data
        let old = self.unit.replace(Some(unit.clone()));
        if let Some(old) = old
            && old.primary() == unit.primary()
        {
            info!("List {} == {}", old.primary(), unit.primary());
            return Some(old);
        }

        let unit_name = unit.primary();

        info!(
            "Unit {:?}, list_store_list {} filter_size {} sort_model_size {}",
            unit_name,
            self.list_store().n_items(),
            self.unit_filter_count(),
            self.unit_list_sort_list_model.borrow().n_items()
        );

        if let Some(unit) = self.tracker.borrow().get(unit) {
            self.unit.replace(Some(unit.clone()));
        } else {
            self.add_one_unit(unit, UnitChange::Add);
        }

        let this = self.downgrade();
        // delay needed to focus on the right row
        let interval = Duration::from_millis(400); //FIXME find better
        glib::timeout_add_local_once(interval, move || {
            let this = upgrade!(this);
            //Don't select and focus if filter out
            let single_selection = this.single_selection();
            let mut unit_found_position = None;
            for position in 0..single_selection.n_items() {
                let object = single_selection.item(position);
                let Some(unit) = object.and_downcast_ref::<UnitInfo>() else {
                    error!("item None");
                    break;
                };

                if unit_name == unit.primary() {
                    unit_found_position = Some(position);
                    break;
                }
            }

            info!("Selection position {:?}", unit_found_position);
            if let Some(row) = unit_found_position {
                info!("Scroll to row {row} fitems {}", single_selection.n_items());
                // single_selection.set_selected(row);
                units_browser!(this).scroll_to(
                    row, // to centerish on the selected unit
                    None,
                    gtk::ListScrollFlags::FOCUS | gtk::ListScrollFlags::SELECT,
                    None,
                );
            } else {
                single_selection.set_selected(gtk::INVALID_LIST_POSITION);
            }
        });
        Some(unit.clone())
    }

    fn filter_list_model(&self) -> &gtk::FilterListModel {
        self.filter_list_model.get().unwrap()
    }

    fn single_selection(&self) -> &gtk::SingleSelection {
        self.single_selection.get().unwrap()
    }

    fn set_unit_favorite(&self, unit: Option<&UnitInfo>) {
        let Some(win) = self.app_window.get() else {
            return;
        };

        let fav = if let Some(unit) = unit {
            let key = UnitKey::new(unit);
            self.favorites.borrow().contains_key(&key)
        } else {
            false
        };

        win.change_action_state(&ACTION_WIN_FAVORITE_SET[4..], &fav.to_variant());
    }

    fn toggle_unit_favorite(&self) {
        let Some(win) = self.app_window.get() else {
            return;
        };

        let Some(unit) = self.unit.borrow().clone() else {
            warn!("No unit selected");
            return;
        };

        let fav_len = self.favorites.borrow().len();
        let key = UnitKey::new(&unit);
        let fav = if self.favorites.borrow().contains_key(&key) {
            self.favorites.borrow_mut().remove(&key);
            false
        } else {
            self.favorites.borrow_mut().insert(key, Some(unit));
            true
        };

        if fav_len != self.favorites.borrow().len() {
            let ref_map = self.favorites.borrow();

            let favorites: Vec<_> = ref_map.keys().collect();

            save_favorites(&favorites);
        }

        debug!("is unit favorite {fav}");
        win.change_action_state(&ACTION_WIN_FAVORITE_SET[4..], &fav.to_variant());

        if let Some(pop) = self.pop_menu.get() {
            pop.set_favorite(fav);
        }
    }

    fn manage_unit_new_remove(&self, signal: SystemdSignal) {
        match signal {
            SystemdSignal::UnitNew(unit_dbus_level, unit_name) => {
                let unit = UnitInfo::from_unit_key(&unit_name, unit_dbus_level);
                self.add_one_unit(&unit, UnitChange::Add);
            }

            SystemdSignal::UnitRemoved(unit_dbus_level, unit_name) => {
                let unit = UnitInfo::from_unit_key(&unit_name, unit_dbus_level);
                self.add_one_unit(&unit, UnitChange::Update);
            }

            _ => {}
        }
    }

    fn can_add_unit_to_view(&self, view: UnitCuratedList, unit: &UnitInfo) -> bool {
        match view {
            UnitCuratedList::Defaut => Self::match_level(unit),
            UnitCuratedList::LoadedUnit => Self::match_level(unit),
            UnitCuratedList::UnitFiles => Self::match_level(unit),
            UnitCuratedList::Services => {
                unit.unit_type() == UnitType::Service && Self::match_level(unit)
            }
            UnitCuratedList::Timers => {
                unit.unit_type() == UnitType::Timer && Self::match_level(unit)
            }
            UnitCuratedList::Sockets => {
                unit.unit_type() == UnitType::Socket && Self::match_level(unit)
            }
            UnitCuratedList::Path => unit.unit_type() == UnitType::Path && Self::match_level(unit),
            UnitCuratedList::Automount => {
                unit.unit_type() == UnitType::Automount && Self::match_level(unit)
            }
            UnitCuratedList::Custom => Self::match_level(unit),
            UnitCuratedList::Favorites => false,
        }
    }

    fn match_level(unit: &UnitInfo) -> bool {
        let screen_level = PREFERENCES.dbus_level();
        let unit_level = unit.dbus_level();
        match (screen_level, unit_level) {
            (DbusLevel::UserSession, UnitDBusLevel::System) => false,
            (DbusLevel::UserSession, _) => true,
            (DbusLevel::System, UnitDBusLevel::UserSession) => false,
            (DbusLevel::System, _) => true,
            (DbusLevel::SystemAndSession, _) => true,
        }
    }

    pub(super) fn add_one_unit(&self, unit: &UnitInfo, change: UnitChange) {
        let view = self.selected_list_view.get();

        if !self.can_add_unit_to_view(view, unit) {
            return;
        }

        let panel = self.downgrade();
        let unit = unit.clone();

        //TODO need set of use cases to test
        glib::spawn_future_local(async move {
            let this = upgrade!(panel);
            match change {
                UnitChange::Add => {
                    info!("Adding unit {} {:?}", unit.dbus_level(), unit.primary());
                    let update = {
                        let mut tracker = this.tracker.borrow_mut();

                        match tracker.entry(&unit) {
                            hash_map::Entry::Occupied(_occupied_entry) => {
                                info!(
                                    "Adding Existing unit {} {:?}",
                                    unit.dbus_level(),
                                    unit.primary()
                                );
                                true
                            }
                            hash_map::Entry::Vacant(vacant_entry) => {
                                let list_store = this.list_store();

                                list_store.insert_sorted(&unit, data::compare_units_func);
                                vacant_entry.insert(unit.clone());

                                if LoadState::Loaded == unit.load_state() {
                                    let count = this.unit_loaded_count.get();
                                    this.set_loaded_units_count(count + 1)
                                }

                                if unit.enable_status() != UnitFileStatus::Unknown {
                                    let count = this.unit_files_count.get();
                                    this.set_unit_files_count(count + 1);
                                }
                                false
                            }
                        }
                    };
                    if update {
                        update_unit_information(&unit).await;
                    }
                }
                UnitChange::Remove => {
                    info!("Removing unit {} {:?}", unit.dbus_level(), unit.primary());

                    let list_store = this.list_store();

                    if let Some((position, _)) = list_store_binary_search(list_store, &unit) {
                        list_store.remove(position);
                    }

                    this.tracker.borrow_mut().remove(&unit);
                    if LoadState::Loaded == unit.load_state() {
                        let count = this.unit_loaded_count.get();
                        if count > 1 {
                            this.set_loaded_units_count(count - 1);
                        }
                    }

                    if unit.enable_status() != UnitFileStatus::Unknown {
                        let count = this.unit_files_count.get();
                        if count > 1 {
                            this.set_unit_files_count(count - 1);
                        }
                    }
                }
                UnitChange::Update => {
                    info!("Update unit {} {:?}", unit.dbus_level(), unit.primary());
                    update_unit_information(&unit).await;
                }
            }
        });
    }

    pub fn selected_unit(&self) -> Option<UnitInfo> {
        self.unit.borrow().clone()
    }

    pub fn set_inter_message(&self, _action: &InterPanelMessage) {}

    fn set_sorter(&self) {
        let units_browser = units_browser!(self);
        let sorter = units_browser.sorter();

        self.unit_list_sort_list_model
            .borrow()
            .set_sorter(sorter.as_ref());

        let current_column_definission_list =
            self.current_column_view_column_definition_list.borrow();

        if let Some((idx, (_id, col_def))) = current_column_definission_list
            .iter()
            .enumerate()
            .find(|(_, (_, col_def))| col_def.sort() != save::SortType::Unset)
        {
            let first_col = units_browser.columns().item(idx as u32);

            //Sort on first column
            let idx_column = first_col.and_downcast_ref::<gtk::ColumnViewColumn>();
            if let Some(sort_type) = col_def.sort().into() {
                units_browser.sort_by_column(idx_column, sort_type);
            }
        } else {
            let first_col = units_browser.columns().item(0);

            //Sort on first column
            let first_column = first_col.and_downcast_ref::<gtk::ColumnViewColumn>();

            units_browser.sort_by_column(first_column, gtk::SortType::Ascending);
        }
        // units_browser.con

        if let Some(col_sorter) = sorter.and_downcast_ref::<gtk::ColumnViewSorter>() {
            col_sorter.connect_primary_sort_order_notify(|cvs| {
                let col = cvs.primary_sort_column();
                if let Some(col) = col {
                    info!(
                        "Column view sorter {:?} {} {:?}",
                        col.id(),
                        cvs.n_sort_columns(),
                        cvs.primary_sort_order()
                    );
                    //TODO see if changind the sorter is needed to ensure tha empty str stays at the bottom
                    //col.set_sorter(sorter);
                    //sysdm-state
                    // sysdm-load
                    // if let Some(sorter) = col.sorter().and_downcast_ref::<gtk::CustomSorter>() {
                    //     //sorter.set_sort_func(sort_func);
                    // }
                }
            });
        }
    }

    pub(super) fn filter_assessor_change(
        &self,
        id: &str,
        new_assessor: Option<Box<dyn UnitPropertyAssessor>>,
        change_type: Option<gtk::FilterChange>,
        update_widget: bool,
    ) {
        debug!("Assessor Change {new_assessor:?} Change Type: {change_type:?}");
        let applied_assessors = self.applied_assessors();

        let add = if let Some(new_assessor) = new_assessor {
            debug!("Add filter id {id}");

            update_search_entry!(self, id, update_widget, new_assessor.text());

            let mut vect = applied_assessors.borrow_mut();

            if let Some(index) = vect.iter().position(|x| x.id() == id) {
                vect[index] = new_assessor;
            } else {
                vect.push(new_assessor);
            }
            true
        } else {
            debug!("Remove filter id {id}");

            applied_assessors.borrow_mut().retain(|x| x.id() != id);

            update_search_entry!(self, id, update_widget, "");
            false
        };

        self.set_filter_column_header_marker(add, id);

        if let Some(change_type) = change_type {
            if let Some(filter) = self.filter_list_model().filter() {
                filter.changed(change_type);
            } else {
                let custom_filter = self.create_custom_filter();
                self.filter_list_model().set_filter(Some(&custom_filter));
            }
        }

        let search_controls = self.search_controls.get().expect("Not Null");
        search_controls.set_filter_is_set(!applied_assessors.borrow().is_empty());

        self.saving_filter(false);
    }

    fn saving_filter(&self, now: bool) {
        if self.filter_write_time.get().is_some() || !self.list_preserve_filters.get() {
            return;
        }

        if now {
            save_filter(self.unit_property_filters.borrow());
        } else {
            let this = self.obj().clone();
            glib::idle_add_local(move || {
                let this = this.imp();
                match this.filter_write_time.get() {
                    Some(time) => {
                        if time > SystemTime::now() {
                            return glib::ControlFlow::Continue;
                        }
                    }
                    None => return glib::ControlFlow::Break,
                }
                this.filter_write_time.replace(None);
                save_filter(this.unit_property_filters.borrow());
                glib::ControlFlow::Break
            });

            let future_time = SystemTime::now() + Duration::from_secs(FILTER_SAVING_DELAY_SECS);
            self.filter_write_time.replace(Some(future_time));
        }
    }

    fn set_filter_column_header_marker(&self, add: bool, id: &str) {
        if let Some((_, unit_prop_selection)) = self
            .current_column_view_column_definition_list
            .borrow()
            .iter()
            .find(|(cid, _)| cid.as_str() == id)
        {
            let col = unit_prop_selection.column();

            let title = if let Some(title) = col.title() {
                title.to_string()
            } else {
                "".to_string()
            };

            let new_title = if add {
                if !title.starts_with(FILTER_MARK) {
                    format!("{FILTER_MARK} {title}")
                } else {
                    title
                }
            } else {
                get_clean_col_title(&title)
            };
            col.set_title(Some(&new_title));
        }
    }

    pub(super) fn clear_filters(&self, filter_key: &str) {
        for property_filter in self.unit_property_filters.borrow().values() {
            let mut prop_filter_mut = property_filter.borrow_mut();

            if filter_key == prop_filter_mut.id() || filter_key == ALL_FILTER_KEY {
                prop_filter_mut.clear_n_apply_filter();
            }
        }

        if filter_key == COL_ID_UNIT || filter_key == ALL_FILTER_KEY {
            let search_controls = self.search_controls.get().expect("Not Null");
            search_controls.imp().clear();
        }
    }

    pub(super) fn button_action(&self, action: &InterPanelMessage) {
        let Some(app_window) = self.app_window.get() else {
            warn!("No app window");
            return;
        };

        app_window.set_inter_message(action);
    }

    fn search_entry_set_text(&self, text: &str) {
        let search_controls = self.search_controls.get().expect("Not Null");

        search_controls.imp().set_search_entry_text(text);
    }

    pub(super) fn update_unit_name_search(&self, text: &str, update_widget: bool) {
        debug!("update_unit_name_search {text}");
        let Some(filter) = self.lazy_get_filter_property(&SysdColumn::Name) else {
            error!("No filter id {COL_ID_UNIT}");
            return;
        };

        let mut filter = filter.borrow_mut();

        let filter = filter
            .as_any_mut()
            .downcast_mut::<FilterText>()
            .expect("downcast to FilterText");

        filter.set_filter_elem(text, update_widget);
    }

    fn applied_assessors(&self) -> &Rc<RefCell<Vec<Box<dyn UnitPropertyAssessor>>>> {
        self.applied_unit_property_filters
            .get_or_init(|| Rc::new(RefCell::new(Vec::new())))
    }

    fn create_custom_filter(&self) -> gtk::CustomFilter {
        let applied_assessors = self.applied_assessors().clone();
        gtk::CustomFilter::new(move |object| {
            let Some(unit) = object.downcast_ref::<UnitInfo>() else {
                error!("some wrong downcast_ref to UnitBinding  {object:?}");
                return false;
            };

            for asserror in applied_assessors.borrow().iter() {
                if !asserror.filter_unit(unit) {
                    return false;
                }
            }
            true
        })
    }

    pub(super) fn lazy_get_filter_property(
        &self,
        id: &SysdColumn,
    ) -> Option<Rc<RefCell<Box<dyn UnitPropertyFilter>>>> {
        let id_str = id.id();

        {
            if let Some(filter) = self.unit_property_filters.borrow().get(id_str) {
                return Some(filter.clone());
            }
        }

        let unit_list_panel = self.obj();

        let case_insensitive_default = self.case_insensitive_default.get();

        let filter: Option<Box<dyn UnitPropertyFilter>> = match id {
            SysdColumn::Name => Some(Box::new(FilterText::new(
                id_str,
                filter_unit_name,
                &unit_list_panel,
                case_insensitive_default,
            ))),
            SysdColumn::Bus => Some(Box::new(FilterElement::new(
                id_str,
                filter_bus_level,
                &unit_list_panel,
            ))),
            SysdColumn::Type => Some(Box::new(FilterElement::new(
                id_str,
                filter_unit_type,
                &unit_list_panel,
            ))),
            SysdColumn::State => Some(Box::new(FilterElement::new(
                id_str,
                filter_enable_status,
                &unit_list_panel,
            ))),
            SysdColumn::Preset => Some(Box::new(FilterElement::new(
                id_str,
                filter_preset,
                &unit_list_panel,
            ))),
            SysdColumn::Load => Some(Box::new(FilterElement::new(
                id_str,
                filter_load_state,
                &unit_list_panel,
            ))),
            SysdColumn::Active => Some(Box::new(FilterElement::new(
                id_str,
                filter_active_state,
                &unit_list_panel,
            ))),
            SysdColumn::SubState => Some(Box::new(FilterElement::new(
                id_str,
                filter_sub_state,
                &unit_list_panel,
            ))),
            SysdColumn::Description => Some(Box::new(FilterText::new(
                id_str,
                filter_unit_description,
                &unit_list_panel,
                case_insensitive_default,
            ))),
            _ => match id.property_type().as_deref() {
                Some("t") => Some(Box::new(FilterNum::<u64>::new(
                    id_str,
                    custom_num::<u64>,
                    &unit_list_panel,
                    id.generate_quark(),
                    UnitPropertyFilterType::NumU64,
                ))),
                Some("s") => Some(Box::new(FilterText::newq(
                    id_str,
                    custom_str,
                    &unit_list_panel,
                    case_insensitive_default,
                    id.generate_quark(),
                ))),
                Some("i") => Some(Box::new(FilterNum::<i32>::new(
                    id_str,
                    custom_num::<i32>,
                    &unit_list_panel,
                    id.generate_quark(),
                    UnitPropertyFilterType::NumI32,
                ))),
                Some("u") => Some(Box::new(FilterNum::<u32>::new(
                    id_str,
                    custom_num::<u32>,
                    &unit_list_panel,
                    id.generate_quark(),
                    UnitPropertyFilterType::NumU32,
                ))),

                Some("b") => Some(Box::new(FilterBool::new(
                    id_str,
                    custom_bool,
                    &unit_list_panel,
                    id.generate_quark(),
                ))),
                Some("q") => Some(Box::new(FilterNum::<u16>::new(
                    id_str,
                    custom_num::<u16>,
                    &unit_list_panel,
                    id.generate_quark(),
                    UnitPropertyFilterType::NumU16,
                ))),
                Some("x") => Some(Box::new(FilterNum::<i64>::new(
                    id_str,
                    custom_num::<i64>,
                    &unit_list_panel,
                    id.generate_quark(),
                    UnitPropertyFilterType::NumI64,
                ))),
                Some(&_) => Some(Box::new(FilterText::newq(
                    id_str,
                    custom_str,
                    &unit_list_panel,
                    case_insensitive_default,
                    id.generate_quark(),
                ))),
                None => {
                    error!(
                        "Filtering for key {id:?} not handled yet, data type {:?}",
                        id.property_type()
                    );
                    None
                }
            },
        };

        if let Some(filter) = filter {
            let mut unit_property_filters = self.unit_property_filters.borrow_mut();
            let filter = Rc::new(RefCell::new(filter));
            unit_property_filters.insert(id_str.to_string(), filter.clone());

            Some(filter)
        } else {
            None
        }
    }

    pub(super) fn set_new_columns(
        &self,
        property_list: IndexMap<String, UnitPropertySelection>,
        fetch_custom_props: bool,
        forward_current_props: bool,
    ) {
        if property_list.is_empty() {
            warn!("Column list empty, Abort");
            return;
        }

        if fetch_custom_props && self.selected_list_view.get() != UnitCuratedList::Custom {
            let settings = systemd_gui::new_settings();

            // to force the action to change the list
            settings
                .set_string(UnitCuratedList::base_action(), UnitCuratedList::Custom.id())
                .inspect_err(|err| {
                    warn!(
                        "Set settings k {} v {} {err:?}",
                        UnitCuratedList::base_action(),
                        UnitCuratedList::Custom.id()
                    )
                })
                .unwrap();
            return;
        }

        let column_view = units_browser!(self);
        let view = self.selected_list_view.get();
        let mut sort_col_id = None;
        let mut sort_col = None;
        let mut direction = gtk::SortType::Ascending;
        //Take priory of default setting or loaded
        if view != UnitCuratedList::Timers {
            let (sort_col, sort_type) = get_sorted_column(column_view);
            sort_col_id = sort_col.and_then(|c| c.id());
            direction = sort_type;
        }

        //Get the current column
        let columns_list_model = column_view.columns();
        let cur_n_items = columns_list_model.n_items();
        let mut current_columns_over = Vec::with_capacity(columns_list_model.n_items() as usize);
        for position in 0..columns_list_model.n_items() {
            let Some(column) = columns_list_model
                .item(position)
                .and_downcast::<gtk::ColumnViewColumn>()
            else {
                warn!("Can't find column");
                continue;
            };

            if forward_current_props
                && let Some(id) = column.id()
                && let Some(prop) = property_list.get(id.as_str())
            {
                let col = prop.column();
                col.set_resizable(column.is_resizable());
                col.set_fixed_width(column.fixed_width());
                col.set_resizable(column.is_resizable());
            }
            current_columns_over.push(column);
        }

        let units_browser = units_browser!(self);
        for (idx, (_, unit_property)) in (0u32..).zip(property_list.iter()) {
            let new_column = unit_property.column();

            if unit_property.use_column() {
                let col = if idx < cur_n_items {
                    let Some(cur_column) = current_columns_over.get(idx as usize) else {
                        warn!("Col None");
                        continue;
                    };

                    UnitPropertySelection::copy_col_to_col(&new_column, cur_column);
                    if sort_col_id == cur_column.id() {
                        sort_col = Some(cur_column.clone());
                    }
                    unit_property.set_column(cur_column);

                    cur_column.clone()
                } else {
                    info!(
                        "Append Column {:?} {:?}",
                        new_column.id(),
                        new_column.title()
                    );
                    units_browser.append_column(&new_column);
                    new_column
                };

                if col.factory().is_none() || col.sorter().is_none() {
                    crate::widget::unit_list::imp::construct::set_column_factory_and_sorter(
                        &col,
                        self.display_color.get(),
                        &unit_property.sysd_column(),
                    );
                }

                if sort_col_id == col.id() {
                    sort_col = Some(col.clone());
                }
            }
        }

        //remove all columns that exceed the new ones
        for column in current_columns_over.iter().skip(property_list.len()) {
            info!(
                "Remove column id {:?} title {:?}",
                column.id(),
                column.title()
            );
            units_browser.remove_column(column);
        }

        if let Some(sorted_col) = sort_col {
            column_view.sort_by_column(Some(&sorted_col), direction);
            for (id, p) in property_list.iter() {
                if Some(id.as_str()) == sort_col_id.as_deref() {
                    let sort_type: save::SortType = direction.into();
                    p.set_sort(sort_type);
                } else {
                    p.set_sort(save::SortType::Unset);
                }
            }
        }

        self.current_column_view_column_definition_list
            .replace(property_list);

        force_expand_on_the_last_visible_column(&columns_list_model);

        if fetch_custom_props {
            let this = self.downgrade();
            glib::spawn_future_local(async move {
                let this = upgrade!(this);
                this.fetch_custom_unit_properties().await
            });
        }
    }

    async fn fetch_custom_unit_properties(&self) {
        let property_list_send = {
            let current_property_list = self.current_column_view_column_definition_list.borrow();

            if current_property_list.is_empty() {
                info!("No extra properties to fetch");
                return;
            }

            info!(
                "!!! Fetching custom unit properties ({})!!!",
                current_property_list.len()
            );
            let mut property_list_send = HashSet::with_capacity(current_property_list.len());

            for (_, unit_property_selection) in current_property_list.iter() {
                //Add custom factory
                unit_property_selection.fill_property_fetcher(&mut property_list_send)
            }

            property_list_send
        };

        let refresh_unit_list_button = upgrade!(self.refresh_unit_list_button);

        let units_list: Vec<_> = self
            .tracker
            .borrow()
            .iter()
            .filter(|(_, unit)| !unit.is_template_unit_file())
            .map(|(key, unit)| {
                (
                    unit.dbus_level(),
                    unit.primary(),
                    unit.object_path(),
                    unit.unit_type(),
                    key.update_properties(),
                )
            })
            .collect();

        let (sender, mut receiver) = tokio::sync::mpsc::channel(100);
        let handle = systemd::runtime().spawn(async move {
            info!("Fetching properties START for {} units", units_list.len());
            for (level, primary_name, object_path, unit_type, update_property_flag) in
                units_list.into_iter()
            {
                let mut cleaned_props: Vec<_> = Vec::with_capacity(property_list_send.len());
                for unitcol in property_list_send
                    .iter()
                    .filter(|item| item.utype() == UnitType::Unit || item.utype() == unit_type)
                {
                    cleaned_props.push((
                        unitcol.utype(),
                        unitcol.property(),
                        unitcol.generate_quark(),
                    ));
                }

                trace!("orignal {:?}", property_list_send);
                trace!("cleaned {:?}", cleaned_props);

                let properties_setter = systemd::fetch_unit_properties(
                    level,
                    &primary_name,
                    &object_path,
                    update_property_flag,
                    cleaned_props,
                )
                .await
                .inspect_err(|err| warn!("Some Error : {err:?}"))
                .unwrap_or(vec![]);

                let result = sender
                    .send((
                        UnitKey::new_string(level, primary_name.to_owned()),
                        properties_setter,
                    ))
                    .await;
                if let Err(err) = result {
                    error!("The channel needs to be open. {err:?}");
                    break;
                }
            }
        });

        self.add_tokio_handle(handle);

        info!("Fetching properties WAIT");
        let list_store = self.list_store();
        while let Some((key, property_value_list)) = receiver.recv().await {
            let unit_map = self.tracker.borrow();
            let Some(unit) = unit_map.get_from_key(&key) else {
                warn!("UnitKey not Found: {key:?}");
                continue;
            };
            let Some((position, _)) = list_store_binary_search(list_store, unit) else {
                warn!("Unit position not Found: {key:?}");
                continue;
            };

            for setter in property_value_list {
                match setter {
                    UnitPropertySetter::FileState(unit_file_status) => {
                        unit.set_enable_status(unit_file_status)
                    }
                    UnitPropertySetter::Description(description) => {
                        unit.set_description(description)
                    }
                    UnitPropertySetter::ActiveState(active_state) => {
                        unit.set_active_state(active_state)
                    }
                    UnitPropertySetter::LoadState(load_state) => unit.set_load_state(load_state),
                    UnitPropertySetter::FragmentPath(_) => {}
                    UnitPropertySetter::UnitFilePreset(preset) => unit.set_preset(preset),
                    UnitPropertySetter::SubState(substate) => unit.set_sub_state(substate),
                    UnitPropertySetter::Custom(quark, owned_value) => {
                        trace!("Custom Prop key: {:?} value: {:?}", quark, owned_value);
                        if &quark
                            == SOCKET_LISTEN_QUARK
                                .get_or_init(|| SysdColumn::SocketListen.generate_quark())
                        {
                            let listens = unit.insert_socket_listen(quark, owned_value.into());
                            for idx in 1..listens {
                                //Frankeinstein
                                let usocket = SocketUnitInfo::from_unit_socket(unit, idx);
                                list_store.append(&usocket);
                            }
                        } else if &quark
                            == PATH_QUARK.get_or_init(|| SysdColumn::Path.generate_quark())
                        {
                            let _listens = unit.insert_socket_listen(quark, owned_value.into());
                        } else {
                            unit.insert_unit_property_value(quark, owned_value.into())
                        }
                    }
                }
            }
            list_store.items_changed(position, 1, 1);
        }

        info!("--- Fetching properties FINISHED ---");

        //FIXME to be able to display custom parameters
        // let cols = self.construct_column_view();
        // self.set_new_columns(cols, false, true);
        // list_store.items_changed(0, list_store.n_items(), list_store.n_items());
        for unit_property_selection in self
            .current_columns()
            .values()
            .filter(|c| c.is_custom() || c.is_derived())
        {
            let column_view_column = unit_property_selection.column();
            if let Some(f) = column_view_column.factory() {
                column_view_column.set_factory(None::<&gtk::ListItemFactory>);
                column_view_column.set_factory(Some(&f));
            }
        }

        // ---------------------------------------------------- Remove above

        if self.unit_filter_count() == 0 {
            if self.list_store().n_items() == 0 {
                self.panel_stack.set_visible_child_name(VIEW_PAGE_UNIT_LIST);
            } else {
                self.panel_stack
                    .set_visible_child_name(VIEW_PAGE_RESTRICTIVE_FILTER);
            }
        }
        refresh_unit_list_button.set_sensitive(true);
    }

    pub fn print_scroll_adj_logs(&self) {
        let va = self.scrolled_window.vadjustment();
        self.print_adjustment("VER", &va);
        let va = self.scrolled_window.hadjustment();
        self.print_adjustment("HON", &va);
    }

    fn print_adjustment(&self, id: &str, adj: &Adjustment) {
        info!(
            "{} lower={} + page={} <= upper={} gap {} step_inc {} page_inc {}",
            id,
            adj.lower(),
            adj.upper(),
            adj.page_size(),
            adj.upper() - (adj.lower() + adj.page_size()),
            adj.step_increment(),
            adj.page_increment()
        );
    }

    pub(super) fn current_columns(&self) -> Ref<'_, IndexMap<String, UnitPropertySelection>> {
        self.current_column_view_column_definition_list.borrow()
    }

    pub(super) fn current_columns_mut(
        &self,
    ) -> RefMut<'_, IndexMap<String, UnitPropertySelection>> {
        self.current_column_view_column_definition_list.borrow_mut()
    }

    pub(super) fn columns(&self) -> gio::ListModel {
        units_browser!(self).columns()
    }

    pub(super) fn default_displayed_columns(&self) -> &IndexMap<String, UnitPropertySelection> {
        self.default_column_view_column_definition_list
            .get_or_init(|| construct::default_column_definition_list(self.display_color.get()))
    }

    pub(super) fn save_config(&self) {
        let view = self.selected_list_view.get();

        let column_view = units_browser!(self);
        let (primary_col, sort_type) = get_sorted_column(column_view);

        let config_id = self.generate_view_config_id();

        save::save_column_config(
            Some(&column_view.columns()),
            &self.current_columns_mut(),
            view,
            primary_col.and_then(|c| c.id()),
            sort_type,
            config_id,
        );
    }

    fn reset_all_columns(&self) {
        let view = self.selected_list_view.get();
        info!("Reseting all columns for View: {:?}", view);

        runtime().block_on(save::delete_column_config(view));

        let cols = self.construct_column_view();
        self.set_new_columns(cols, false, false);
        // self.fill_store(None);
    }

    fn generate_view_config_id(&self) -> u32 {
        let id: u32 = match self.dbus_level.get() {
            DbusLevel::UserSession | DbusLevel::System => 0,
            DbusLevel::SystemAndSession => 1,
        };

        // let idf = if self.include_unit_files.get() { 2 } else { 0 };
        // id | idf
        id
    }

    fn add_tokio_handle(&self, handle: tokio::task::JoinHandle<()>) {
        let ah = handle.abort_handle();
        self.abort_handles.borrow_mut().push(ah);
    }

    fn aborts_handles(&self) {
        for ah in self.abort_handles.borrow().iter() {
            ah.abort();
        }
    }

    fn set_loaded_units_count(&self, count: u32) {
        self.unit_loaded_count.set(count);
        self.update_unit_loaded_label();
    }

    fn set_unit_files_count(&self, count: u32) {
        self.unit_files_count.set(count);
        self.update_unit_file_label();
    }

    fn unit_filter_count(&self) -> u32 {
        self.filter_list_model().n_items()
    }

    fn set_unit_filter_count(&self, count: u32) {
        debug!("Filter Count {}", count);

        // let filter_item = self.unit_filter_count();
        if count == 0 {
            let interval = Duration::from_millis(500); //FIXME find better
            let this = self.downgrade();
            glib::timeout_add_local_once(interval, move || {
                let this = upgrade!(this);
                //Check again
                if this.unit_filter_count() == 0 {
                    this.panel_stack
                        .set_visible_child_name(VIEW_PAGE_RESTRICTIVE_FILTER);
                }
            });
        } else {
            self.update_unit_displayed_label();
            self.panel_stack.set_visible_child_name(VIEW_PAGE_UNIT_LIST);
        }
    }

    fn set_case_insensitive_default(&self, case_insensitive_default: bool) {
        if self.case_insensitive_default.get() == case_insensitive_default {
            return;
        }

        self.case_insensitive_default.set(case_insensitive_default);

        for filter in self.unit_property_filters.borrow().values() {
            let mut filter = filter.borrow_mut();

            let Some(filter_text) = filter.as_any_mut().downcast_mut::<FilterText>() else {
                continue;
            };

            filter_text.set_filter_match_case_insensitive(case_insensitive_default, false);
        }
    }

    fn retreive_favorites(&self) {
        let list_panel = self.obj().clone();
        glib::spawn_future_local(async move {
            // Deactivate the button until the operation is done
            let (sender, receiver) = tokio::sync::oneshot::channel();
            systemd::runtime().spawn(async move {
                let favorites = favorites::load_favorites().map(|favorites| {
                    favorites
                        .favorites
                        .into_iter()
                        .map(|favorite| UnitKey::new_string(favorite.bus.into(), favorite.unit))
                        .collect::<Vec<_>>()
                });

                if sender.send(favorites).is_err() {
                    warn!("Error send favorites");
                }
            });

            let Ok(Some(returned_fav)) = receiver
                .await
                .inspect_err(|err| error!("Tokio channel dropped {err:?}"))
            else {
                return;
            };

            #[allow(clippy::mutable_key_type)]
            let favorites_map = returned_fav.into_iter().map(|key| (key, None)).collect();
            let list_panel_imp = list_panel.imp();
            list_panel_imp.favorites.replace(favorites_map);

            //Because the listing often happen before the load
            if list_panel_imp.selected_list_view.get() == UnitCuratedList::Favorites
                && let Err(err) = list_panel.activate_action(ACTION_WIN_REFRESH_UNIT_LIST, None)
            {
                warn!("call action {ACTION_WIN_REFRESH_UNIT_LIST} error: {err}");
            }
        });
    }

    pub(super) fn is_favorite(&self, unit: &UnitInfo) -> bool {
        let key = UnitKey::new(unit);
        self.favorites.borrow().contains_key(&key)
    }

    fn process_signals(&self) {
        let list_panel = self.obj().clone();
        glib::spawn_future_local(async move {
            info!("Start processing signals");
            let (sender, mut receiver) = mpsc::channel(400);
            let _handle = runtime().spawn(async { unit_load_batch(sender).await });

            while let Some(signal) = receiver.recv().await {
                info!("Received Signal {:?}", signal);
                list_panel.imp().manage_unit_new_remove(signal);
            }
        });
    }

    fn focus_on_row(&self, force_selected_index: u32) {
        let fitems = self.unit_filter_count();
        if fitems == 0 {
            info!("No items to scroll to filter too restrictive");
            self.panel_stack
                .set_visible_child_name(VIEW_PAGE_RESTRICTIVE_FILTER);
            return;
        }

        if force_selected_index == gtk::INVALID_LIST_POSITION {
            self.single_selection()
                .set_selected(gtk::INVALID_LIST_POSITION);
            return;
        }

        info!("Focus on selected unit list row (index {force_selected_index})");

        let units_browser = units_browser!(self).clone();

        //needs a bit of time to rendering  the list, then I found this hack
        let interval = Duration::from_millis(100); //FIXME find better
        glib::timeout_add_local_once(interval, move || {
            // glib::spawn_future_local(async move {
            // Deactivate the button until the operation is done

            // Set sensitivity of button to `enable_button`

            units_browser.scroll_to(
                force_selected_index, // to centerish on the selected unit
                None,
                gtk::ListScrollFlags::FOCUS | gtk::ListScrollFlags::SELECT,
                None,
            );
        });
    }

    pub(super) fn on_close_request(&self) {
        self.saving_filter(true);
    }
}

async fn update_unit_information(unit: &UnitInfo) {
    //TODO check if enable and active status in batch
    if let Err(err) =
        crate::widget::control_action_dialog::imp::complete_unit_information(unit).await
    {
        warn!("Complete Unit error {:?}", err)
    }
}

async fn add_unit_async(
    list_store: &gio::ListStore,
    unit: &UnitInfo,
    tracker: &mut UnitTracker,
    key: UnitKey,
) -> u32 {
    tracker.insert(key, unit.clone());
    list_store.insert_sorted(unit, data::compare_units_func)
}

fn add_unit(
    list_store: &gio::ListStore,
    unit: &UnitInfo,
    tracker: &mut UnitTracker,
    key: UnitKey,
) -> u32 {
    tracker.insert(key, unit.clone());
    list_store.insert_sorted(unit, data::compare_units_func)
}

fn list_store_binary_search(store: &gio::ListStore, unit: &UnitInfo) -> Option<(u32, UnitInfo)> {
    let mut low = 0;
    let mut high = store.n_items();

    while low < high {
        let mid = low + (high - low) / 2;

        // debug!("{low} {high} {mid}");

        // Retrieve and downcast the item at `mid` (automatically unreffed when dropped)
        let item = store.item(mid);
        let cmp_item = item.and_downcast::<UnitInfo>().expect("Item type mismatch");

        // let cmp = data::compare_units(unit, cmp_item);
        // debug!("cmp {:?}", cmp);

        match data::compare_units(unit, &cmp_item) {
            std::cmp::Ordering::Greater => low = mid + 1,
            std::cmp::Ordering::Less => high = mid,
            std::cmp::Ordering::Equal => {
                return Some((mid, cmp_item));
            }
        }
    }
    None
}

async fn update_unit(
    list_store: &gio::ListStore,
    flags: flagset::FlagSet<systemd::UnitPropertiesFlags>,
    unit_file: ListedUnitFile,
    key: &UnitKey,
    unit: &UnitInfo,
) {
    key.intersec(flags);

    if let Some((position, unit_found)) = list_store_binary_search(list_store, unit) {
        list_store.items_changed(position, 1, 1);
        unit_found.update_from_unit_file(unit_file);
    } else {
        warn!("Unit not found {} {}", unit.dbus_level(), unit.primary());
    }
}

fn get_sorted_column(
    column_view: &gtk::ColumnView,
) -> (Option<gtk::ColumnViewColumn>, gtk::SortType) {
    let binding = column_view.sorter();
    let Some(sorter) = binding.and_downcast_ref::<gtk::ColumnViewSorter>() else {
        return (None, gtk::SortType::Ascending);
    };

    let (primary_col, sort_type) = sorter.nth_sort_column(0);
    (primary_col, sort_type)
}

async fn unit_load_batch(sender: mpsc::Sender<SystemdSignal>) {
    let systemd_signal_receiver: Receiver<systemd::SystemdSignal> =
        init_signal_watcher(UnitDBusLevel::Both).await;

    let stream = tokio_stream::wrappers::BroadcastStream::new(systemd_signal_receiver);

    let batch_stream = stream
        .filter(|batch_result| {
            matches!(
                batch_result,
                Ok(SystemdSignal::UnitNew(_, _)) | Ok(SystemdSignal::UnitRemoved(_, _,))
            )
        })
        .chunks_timeout(1000, Duration::from_millis(1000));

    tokio::pin!(batch_stream);

    while let Some(signals) = batch_stream.next().await {
        let mut set = HashSet::with_capacity(signals.len());

        for signal in signals.into_iter().filter_map(|result| result.ok()) {
            let toggled = signal.toggle_unit();

            //TODO check if it needs order
            if !set.remove(&toggled) {
                set.insert(toggled.toggle_unit());
            }
        }
        debug!("new/rem unit len {}", set.len());
        for signal in set {
            if let Err(err) = sender.send(signal).await {
                warn!("Sender Unit New/Removed Error {:?}", err);
            }
        }
    }

    warn!("Signal Browser End receiving signals")
}

macro_rules! dbus_call {
    ($int_level:expr, $handles:expr, $module:ident :: $func:ident) => {{
        match $int_level {
            DbusLevel::SystemAndSession => {
                $handles.push(tokio::spawn($module::$func(UnitDBusLevel::System)));
                $handles.push(tokio::spawn($module::$func(UnitDBusLevel::UserSession)));
            }
            DbusLevel::System => {
                $handles.push(tokio::spawn($module::$func(UnitDBusLevel::System)));
            }
            DbusLevel::UserSession => {
                $handles.push(tokio::spawn($module::$func(UnitDBusLevel::UserSession)));
            }
        }
    }};
}

impl UnitListPanelImp {
    async fn retrieve_unit_list(
        &self,
        int_level: DbusLevel,
    ) -> Result<Vec<ListUnitResponse>, bool> {
        let (sender_syst, receiver_syst) = tokio::sync::oneshot::channel();
        let include_unit_files = self.include_unit_files.get();
        let view = self.selected_list_view.get();
        let handle = if view == UnitCuratedList::Favorites {
            let mut system: Vec<String> = Vec::new();
            let mut user_session: Vec<String> = Vec::new();
            for key in self.favorites.borrow().keys() {
                if key.level() == UnitDBusLevel::System {
                    system.push(key.unit_names().to_owned());
                } else {
                    user_session.push(key.unit_names().to_owned());
                }
            }

            systemd::runtime().spawn(async move {
                let mut handles = Vec::with_capacity(4);

                if !system.is_empty() {
                    handles.push(tokio::spawn(systemd::list_loaded_units_list(
                        UnitDBusLevel::System,
                        system.clone(),
                    )));
                    handles.push(tokio::spawn(systemd::list_unit_files_list(
                        UnitDBusLevel::System,
                        system,
                    )));
                }

                if !user_session.is_empty() {
                    handles.push(tokio::spawn(systemd::list_loaded_units_list(
                        UnitDBusLevel::UserSession,
                        user_session.clone(),
                    )));
                    handles.push(tokio::spawn(systemd::list_unit_files_list(
                        UnitDBusLevel::UserSession,
                        user_session,
                    )));
                }

                send_unit_list(sender_syst, handles).await;
            })
        } else {
            systemd::runtime().spawn(async move {
                let mut handles = Vec::with_capacity(4);

                match view {
                    UnitCuratedList::Defaut
                    | UnitCuratedList::Custom
                    | UnitCuratedList::LoadedUnit => {
                        dbus_call!(int_level, handles, systemd::list_loaded_units)
                    }
                    UnitCuratedList::Timers => {
                        dbus_call!(int_level, handles, systemd::list_loaded_units_timers)
                    }
                    UnitCuratedList::Sockets => {
                        dbus_call!(int_level, handles, systemd::list_loaded_units_sockets)
                    }
                    UnitCuratedList::Path => {
                        dbus_call!(int_level, handles, systemd::list_loaded_units_paths)
                    }
                    UnitCuratedList::Automount => {
                        dbus_call!(int_level, handles, systemd::list_loaded_units_automounts)
                    }
                    UnitCuratedList::Services => {
                        dbus_call!(int_level, handles, systemd::list_loaded_units_services)
                    }
                    UnitCuratedList::Favorites | UnitCuratedList::UnitFiles => {}
                }

                match view {
                    UnitCuratedList::Defaut
                    | UnitCuratedList::Custom
                    | UnitCuratedList::UnitFiles => {
                        dbus_call!(int_level, handles, systemd::list_unit_files)
                    }
                    UnitCuratedList::Timers if include_unit_files => {
                        dbus_call!(int_level, handles, systemd::list_unit_files_timers)
                    }
                    UnitCuratedList::Services if include_unit_files => {
                        dbus_call!(int_level, handles, systemd::list_unit_files_services)
                    }
                    UnitCuratedList::Sockets if include_unit_files => {
                        dbus_call!(int_level, handles, systemd::list_unit_files_sockets)
                    }
                    UnitCuratedList::Path if include_unit_files => {
                        dbus_call!(int_level, handles, systemd::list_unit_files_paths)
                    }
                    UnitCuratedList::Automount if include_unit_files => {
                        dbus_call!(int_level, handles, systemd::list_unit_files_automounts)
                    }
                    UnitCuratedList::Favorites
                    | UnitCuratedList::LoadedUnit
                    | UnitCuratedList::Timers
                    | UnitCuratedList::Services
                    | UnitCuratedList::Sockets
                    | UnitCuratedList::Path
                    | UnitCuratedList::Automount => {}
                }

                send_unit_list(sender_syst, handles).await;
            })
        };

        self.add_tokio_handle(handle);

        receiver_syst.await.unwrap_or_else(|err| {
            error!("Tokio receiver works, {err:?}");
            Err(true)
        })
    }

    fn set_summary_width(&self, width: SummaryWidth) {
        let old = self.summary_width.get();
        self.summary_width.set(width);

        if old != width {
            self.update_unit_loaded_label();
            self.update_unit_file_label();
            self.update_unit_displayed_label();
        }
    }

    fn update_unit_loaded_label(&self) {
        let message = match self.summary_width.get() {
            SummaryWidth::Long => format2!(
                //Unit list summary long description
                pgettext("browser", "{} Loaded Units"),
                self.unit_loaded_count.get()
            ),
            SummaryWidth::Medium => format2!(
                //Unit list summary medium description
                pgettext("browser", "{} Loaded"),
                self.unit_loaded_count.get()
            ),
            SummaryWidth::Short => self.unit_loaded_count.get().to_string(),
        };

        self.unit_loaded_count_label.set_label(&message);
    }

    fn update_unit_file_label(&self) {
        let message = match self.summary_width.get() {
            SummaryWidth::Long => format2!(
                //Unit list summary long description
                pgettext("browser", "{} Units Files"),
                self.unit_files_count.get()
            ),
            SummaryWidth::Medium => {
                //Unit list summary medium description
                format2!(pgettext("browser", "{} Files"), self.unit_files_count.get())
            }
            SummaryWidth::Short => self.unit_files_count.get().to_string(),
        };

        self.unit_file_count_label.set_label(&message);
    }

    fn update_unit_displayed_label(&self) {
        let message = match self.summary_width.get() {
            SummaryWidth::Long => format2!(
                //Unit list summary long description
                pgettext("browser", "{} Total units displayed"),
                self.unit_filter_count()
            ),
            SummaryWidth::Medium => {
                format2!(
                    //Unit list summary medium description
                    pgettext("browser", "{} Units"),
                    self.unit_filter_count()
                )
            }
            SummaryWidth::Short => self.unit_filter_count().to_string(),
        };

        self.unit_filtered_count_label.set_label(&message);
    }
}

async fn send_unit_list(
    sender_syst: tokio::sync::oneshot::Sender<Result<Vec<ListUnitResponse>, bool>>,
    handles: Vec<tokio::task::JoinHandle<Result<ListUnitResponse, systemd::errors::SystemdErrors>>>,
) {
    let mut results = Vec::with_capacity(handles.len());
    let mut error = false;
    for handle in handles {
        let Ok(r) = handle
            .await
            .inspect_err(|err| error!("Unit List Join Error: {err:?}"))
        else {
            error = true;
            continue;
        };

        let Ok(x) = r.inspect_err(|err| error!("Unit List Call Error: {err:?}")) else {
            error = true;
            continue;
        };
        results.push(x);
    }

    let result = if error { Err(error) } else { Ok(results) };
    sender_syst
        .send(result)
        .expect("The channel needs to be open.");
}

fn force_expand_on_the_last_visible_column(columns_list_model: &gio::ListModel) {
    if let Some(column) = columns_list_model
        .iter::<gtk::ColumnViewColumn>()
        .rev()
        .filter_map(|item| item.ok())
        .next()
    {
        column.set_expand(true);
    }
}

// The central trait for subclassing a GObject
#[glib::object_subclass]
impl ObjectSubclass for UnitListPanelImp {
    const NAME: &'static str = "UnitListPanel";
    type Type = super::UnitListPanel;
    type ParentType = gtk::Box;

    fn class_init(klass: &mut Self::Class) {
        // The layout manager determines how child widgets are laid out.
        klass.bind_template();
        klass.bind_template_callbacks();
    }

    fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
        obj.init_template();
    }
}

#[glib::derived_properties]
impl ObjectImpl for UnitListPanelImp {
    fn constructed(&self) {
        self.parent_constructed();
        self.dbus_level.set(PREFERENCES.dbus_level());

        let settings = systemd_gui::new_settings();

        let unit_list = self.obj().clone();

        settings
            .bind(
                KEY_PREF_UNIT_LIST_DISPLAY_COLORS,
                &unit_list,
                "display-color",
            )
            .build();

        settings
            .bind::<UnitListPanel>(
                &WIN_ACTION_INCLUDE_UNIT_FILES[4..],
                &self.obj(),
                &WIN_ACTION_INCLUDE_UNIT_FILES[4..],
            )
            .build();

        let unit_list_panel = self.obj().clone();

        //Store -> Filter -> Sort -> Selection

        let filter_list_model =
            gtk::FilterListModel::new(Some(self.list_store().clone()), None::<gtk::Filter>);
        let sort_list_model =
            gtk::SortListModel::new(Some(filter_list_model.clone()), None::<gtk::Sorter>);
        let single_selection = gtk::SingleSelection::builder()
            .model(&sort_list_model)
            .autoselect(false)
            .build();
        let column_view = gtk::ColumnView::builder()
            .model(&single_selection)
            .reorderable(true)
            .build();

        let view = settings.string(UnitCuratedList::base_action());
        let view: UnitCuratedList = view.into();
        self.selected_list_view.set(view);
        let column_view_column_definition_list = self.construct_column_view();
        for (_, unit_property_selection) in column_view_column_definition_list.iter() {
            column_view.append_column(&unit_property_selection.column());
        }

        let sorter = column_view.sorter();
        sort_list_model.set_sorter(sorter.as_ref());

        self.scrolled_window.set_child(Some(&column_view));
        self.units_browser.get_or_init(|| column_view);
        let _ = self.single_selection.set(single_selection);
        let _ = self.filter_list_model.set(filter_list_model);
        self.unit_list_sort_list_model.replace(sort_list_model);

        let column_view_column_list = self.generate_column_list();

        self.current_column_view_column_definition_list
            .replace(column_view_column_definition_list);

        let current_column_view_column_definition_list =
            self.current_column_view_column_definition_list.borrow();
        column_factories::setup_factories(
            &unit_list_panel,
            &column_view_column_list,
            &current_column_view_column_definition_list,
        );

        settings.connect_changed(
            Some(KEY_PREF_UNIT_LIST_DISPLAY_COLORS),
            move |_settings, _key| {
                let display_color = unit_list_panel.display_color();
                info!("Change preference setting \"display color\" to {display_color}");
                let column_view_column_list = unit_list_panel.imp().generate_column_list();

                let current_column_view_column_definition_list = unit_list_panel
                    .imp()
                    .current_column_view_column_definition_list
                    .borrow();
                column_factories::setup_factories(
                    &unit_list_panel,
                    &column_view_column_list,
                    &current_column_view_column_definition_list,
                );
            },
        );

        let custom_filter = self.create_custom_filter();
        self.filter_list_model().set_filter(Some(&custom_filter));

        self.filter_list_model()
            .bind_property::<UnitListPanel>("n-items", &self.obj(), "unit-filtered-count")
            .build();

        let search_controls = UnitListSearchControls::new(&self.obj());
        self.search_bar.set_child(Some(&search_controls));

        self.search_controls
            .set(search_controls)
            .expect("Search entry set once");

        let units_browser = units_browser!(self);
        {
            let unit_list = self.obj().clone();
            self.scrolled_window
                .vadjustment()
                .connect_changed(move |_adjustment| {
                    unit_list.imp().focus_on_row(gtk::INVALID_LIST_POSITION);
                });
        }

        settings
            .bind(
                &KEY_PREF_UNIT_LIST_DISPLAY_SUMMARY[4..],
                &self.summary.get(),
                "visible",
            )
            .build();

        units_browser.connect_activate(|_a, row| info!("Unit row position {row}")); //TODO make selection

        force_expand_on_the_last_visible_column(&units_browser.columns());

        settings
            .bind::<UnitListPanel>(
                KEY_PREF_CASE_INSENSITIVE_DEFAULT,
                &self.obj(),
                "case-insensitive-default",
            )
            .build();

        settings
            .bind::<UnitListPanel>(
                KEY_PREF_LIST_PRESERVE_FILTERS,
                &self.obj(),
                "list-preserve-filters",
            )
            .build();

        self.retreive_favorites();

        self.process_signals();
        let condition = adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            MEDIUM_THRESHOLD,
            adw::LengthUnit::Px,
        );
        let breakpoint = adw::Breakpoint::new(condition);
        let this = self.downgrade();
        breakpoint.connect_apply(move |_| {
            debug!("Condition Medium Apply");
            let this = upgrade!(this);
            this.set_summary_width(SummaryWidth::Medium);
        });
        let this = self.downgrade();
        breakpoint.connect_unapply(move |_| {
            debug!("Condition Medium UnApply");
            let this = upgrade!(this);
            this.set_summary_width(SummaryWidth::Long);
        });

        self.breakpoint_bin.add_breakpoint(breakpoint);

        let condition = adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            290.0,
            adw::LengthUnit::Px,
        );
        let breakpoint = adw::Breakpoint::new(condition);
        let this = self.downgrade();
        breakpoint.connect_apply(move |_| {
            debug!("Condition Low Apply");
            let this = upgrade!(this);
            this.set_summary_width(SummaryWidth::Short);
        });
        let this = self.downgrade();
        breakpoint.connect_unapply(move |_| {
            debug!("Condition Low UnApply");
            let this = upgrade!(this);
            this.set_summary_width(SummaryWidth::Medium);
        });
        self.breakpoint_bin.add_breakpoint(breakpoint);
    }
}

impl WidgetImpl for UnitListPanelImp {}
impl BoxImpl for UnitListPanelImp {}

#[cfg(test)]
mod test {
    use gio::prelude::ListModelExt;
    use glib::object::Cast;
    use systemd::data::UnitInfo;
    use test_base::init_logs;
    use tracing::info;

    use super::*;

    #[test]
    fn test_reverse() {
        for i in (0..10).rev() {
            println!("{i}")
        }
    }

    #[test]
    fn test_insert_in_order() {
        init_logs();
        let list = [
            UnitInfo::from_unit_key("test2.service", base::enums::UnitDBusLevel::UserSession),
            UnitInfo::from_unit_key("test2.service", base::enums::UnitDBusLevel::System),
            UnitInfo::from_unit_key("test1.service", base::enums::UnitDBusLevel::System),
            UnitInfo::from_unit_key("test1.service", base::enums::UnitDBusLevel::UserSession),
        ];

        let store = gio::ListStore::new::<UnitInfo>();
        for unit in list.iter() {
            store.insert_sorted(unit, data::compare_units_func);
        }

        let mut vec = Vec::new();
        for position in 0..store.n_items() {
            if let Some(item) = store.item(position)
                && let Ok(unit) = item.downcast::<UnitInfo>()
            {
                info!("{} {}", unit.dbus_level(), unit.primary());

                vec.push((unit, position));
            }
        }

        //Test if we can find all items
        for (unit, pos) in vec {
            let found = list_store_binary_search(&store, &unit);

            assert!(found.is_some());
            if let Some((found_pos, _)) = found {
                assert_eq!(pos, found_pos);
            }
        }
    }
}
