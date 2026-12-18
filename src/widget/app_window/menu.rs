use crate::{
    analyze::build_analyze_window,
    consts::{
        ACTION_APP_ANALYZE_BLAME, ACTION_APP_DAEMON_RELOAD_BUS, ACTION_APP_SYSTEMD_MANAGER,
        ACTION_APP_SYSTEMD_MANAGER_RESET_FAILED, ACTION_APP_SYSTEMD_PARAMS,
    },
    systemd, systemd_gui, upgrade,
    widget::{
        app_window::AppWindow,
        close_window_shortcut, info_window,
        preferences::{
            PreferencesDialog,
            data::{DbusLevel, PREFERENCES},
        },
        signals_dialog::SignalsWindow,
        systemd_manager::SystemdManagerDialog,
    },
};
use adw::prelude::*;
use base::{consts::APP_ID, enums::UnitDBusLevel};
use gettextrs::{gettext, pgettext};
use glib::VariantTy;
use gtk::{gdk, gio, glib, prelude::ActionMapExtManual};
use std::{collections::BTreeSet, env, fmt::Write};
use systemd::format2;
use tracing::{error, info, warn};

pub const APP_TITLE: &str = "SysD Manager";

include!(concat!(env!("OUT_DIR"), "/release_notes.rs"));

pub fn on_startup(app: &adw::Application) {
    let about = gio::ActionEntry::builder("about")
        .activate(|application: &adw::Application, _, _| {
            let about = create_about();
            if let Some(win) = application.active_window() {
                about.present(Some(&win));
            } else {
                about.present(None::<&gtk::Widget>);
            }
        })
        .build();

    let analyze_blame = gio::ActionEntry::builder(&ACTION_APP_ANALYZE_BLAME[4..])
        .activate(|application: &adw::Application, _b, _c| {
            let wins = application.windows();
            match build_analyze_window() {
                Ok(analyze_blame_window) => {
                    if let Some(first_window) = wins.first() {
                        analyze_blame_window.set_transient_for(Some(first_window));
                        analyze_blame_window.set_modal(false);
                    }

                    analyze_blame_window.present();
                }
                Err(sd_error) => {
                    let resp = sd_error.gui_description();

                    if let Some(resp) = resp {
                        let alert = adw::AlertDialog::builder()
                            .heading("Unavailable")
                            .body_use_markup(true)
                            .body(resp)
                            .close_response("close")
                            .build();

                        alert.add_response("close", "Close");

                        let firt_window = wins.first();
                        alert.present(firt_window);
                    }
                }
            };
        })
        .build();

    let signals = gio::ActionEntry::builder("signals")
        .activate(|application: &adw::Application, _, _| {
            let Some(window) = application.active_window() else {
                warn!("No window");
                return;
            };

            let Some(app_window) = window.downcast_ref::<AppWindow>() else {
                warn!("No app window");
                return;
            };

            let signals_window = if let Some(signals_window) = app_window.signals_window() {
                signals_window
            } else {
                let signals_window = SignalsWindow::new(app_window);
                app_window.set_signal_window(Some(&signals_window));
                //signals_window.set_transient_for(Some(&window));
                signals_window
            };

            signals_window.present();
        })
        .build();

    let systemd_info = gio::ActionEntry::builder(&ACTION_APP_SYSTEMD_MANAGER[4..])
        .activate(|application: &adw::Application, _, _| {
            let Some(app_win_op) = application
                .active_window()
                .and_downcast_ref::<AppWindow>()
                .cloned()
            else {
                error!("Not an AppWindow");
                return;
            };

            let win = app_win_op.clone();
            let application = application.clone();
            system_user_dialog(app_win_op, PREFERENCES.dbus_level(), move |level| {
                let systemd_info_window = SystemdManagerDialog::new(level);

                systemd_info_window.set_transient_for(Some(&win));
                systemd_info_window.set_modal(false);
                application.add_window(&systemd_info_window);

                systemd_info_window.present();
            });
        })
        .build();

    let systemd_params = gio::ActionEntry::builder(&ACTION_APP_SYSTEMD_PARAMS[4..])
        .activate(|application: &adw::Application, _, _| {
            let systemd_info_window = info_window::InfoWindow::new(None);
            systemd_info_window.fill_systemd_info();

            if let Some(first_window) = application.windows().first() {
                systemd_info_window.set_transient_for(Some(first_window));
                systemd_info_window.set_modal(true);
            }

            systemd_info_window.present();
        })
        .build();

    const ACTION_NAME_PREFERENCES: &str = "app.preferences";
    let preferences_action_entry: gio::ActionEntry<adw::Application> =
        gio::ActionEntry::builder(&ACTION_NAME_PREFERENCES[4..])
            .activate(|application: &adw::Application, _, _| {
                if let Some(win) = application.active_window() {
                    let app_window: Option<&AppWindow> = win.downcast_ref::<AppWindow>();

                    let pdialog = PreferencesDialog::new(app_window);
                    pdialog.present(Some(&win));
                    //pdialog.present(Some(&win));
                    //gtk::prelude::GtkWindowExt::present(&pdialog);
                } else {
                    let pdialog = PreferencesDialog::new(None);
                    pdialog.present(None::<&gtk::Widget>);
                }
            })
            .build();

    const ACTION_NAME_PROXY_MANAGEMENT: &str = "app.proxy-management";
    #[cfg(not(any(feature = "flatpak", feature = "appimage")))]
    {
        let proxy_management_action_entry: gio::ActionEntry<adw::Application> =
            gio::ActionEntry::builder(&ACTION_NAME_PROXY_MANAGEMENT[4..])
                .activate(|application: &adw::Application, _, _| {
                    if let Some(win) = application.active_window() {
                        let app_window: Option<&AppWindow> = win.downcast_ref::<AppWindow>();

                        let pdialog = PreferencesDialog::new(app_window);
                        pdialog.set_visible_page_name("proxy");
                        pdialog.present(Some(&win));
                        //pdialog.present(Some(&win));
                        //gtk::prelude::GtkWindowExt::present(&pdialog);
                    } else {
                        let pdialog = PreferencesDialog::new(None);
                        pdialog.present(None::<&gtk::Widget>);
                    }
                })
                .build();

        app.add_action_entries([proxy_management_action_entry]);
    }
    app.set_accels_for_action(ACTION_NAME_PROXY_MANAGEMENT, &["<Ctrl>period"]);

    let daemon_reload_all_units_with_bus: gio::ActionEntry<adw::Application> =
        gio::ActionEntry::builder(&ACTION_APP_DAEMON_RELOAD_BUS[4..])
            .activate(
                |application: &adw::Application, simple_action, variant: Option<&glib::Variant>| {
                    let Some(app_win_op) = application
                        .active_window()
                        .and_downcast_ref::<AppWindow>()
                        .cloned()
                    else {
                        error!("Not an AppWindow");
                        return;
                    };
                    let dbus_level = variant.and_then(|v| v.get::<u8>());
                    info!("Daemon Reload {:?}", dbus_level);
                    let dbus_level = match dbus_level {
                        Some(0) => DbusLevel::System,
                        Some(1) => DbusLevel::UserSession,
                        Some(2) => DbusLevel::SystemAndSession,
                        _ => {
                            warn!("No user session specified, using default");
                            PREFERENCES.dbus_level()
                        }
                    };
                    let simple_action = simple_action.clone();
                    daemon_reload_with_dialog(simple_action, app_win_op, dbus_level);
                },
            )
            .parameter_type(Some(VariantTy::BYTE))
            .build();

    let reset_failed: gio::ActionEntry<adw::Application> =
        gio::ActionEntry::builder(&ACTION_APP_SYSTEMD_MANAGER_RESET_FAILED[4..])
            .activate(
                |application: &adw::Application,
                 simple_action,
                 _variant: Option<&glib::Variant>| {
                    let Some(app_win_op) = application
                        .active_window()
                        .and_downcast_ref::<AppWindow>()
                        .cloned()
                    else {
                        error!("Not an AppWindow");
                        return;
                    };
                    let dbus_level = match PREFERENCES.dbus_level() {
                        DbusLevel::UserSession => UnitDBusLevel::UserSession,
                        _ => UnitDBusLevel::System,
                    };
                    let simple_action = simple_action.clone();
                    app_win_op.reset_failed(simple_action, dbus_level);
                },
            )
            .build();

    app.set_accels_for_action(ACTION_NAME_PREFERENCES, &["<Ctrl>comma"]);

    app.add_action_entries([
        about,
        analyze_blame,
        systemd_info,
        systemd_params,
        preferences_action_entry,
        signals,
        daemon_reload_all_units_with_bus,
        reset_failed,
    ]);
}

fn daemon_reload_with_dialog(
    simple_action: gio::SimpleAction,
    app_win_op: AppWindow,
    dbus_level: DbusLevel,
) {
    let win = app_win_op.downgrade();
    let sa = simple_action.downgrade();
    system_user_dialog(app_win_op, dbus_level, move |a| {
        let win = upgrade!(win);
        let simple_action = upgrade!(sa);
        daemon_reload(simple_action, win, a)
    })
}

fn system_user_dialog(
    app_win_op: AppWindow,
    dbus_level: DbusLevel,
    func: impl Fn(UnitDBusLevel) + 'static,
) {
    match dbus_level {
        DbusLevel::System => func(UnitDBusLevel::System),
        DbusLevel::UserSession => func(UnitDBusLevel::UserSession),
        DbusLevel::SystemAndSession => {
            {
                const SYSTEM: &str = "system";
                const USER: &str = "user";
                const CLOSE: &str = "zclose";

                //Select bus Dialog Body
                let body = pgettext(
                    "manager",
                    "Need to determine the instance to use for daemon reload.\n\n\
                        Please select either <b>System</b> or <b>User\u{00A0}Session</b> instance.",
                );

                //Select instance Dialog Heading
                let heading = pgettext("manager", "Select instance");
                let alert = adw::AlertDialog::builder()
                    .heading(heading)
                    .body_use_markup(true)
                    .body(body)
                    .close_response(CLOSE)
                    .can_close(true)
                    .build();

                let system = pgettext("manager", "_System");
                let user_session = pgettext("manager", "_User Session");
                let cancel = pgettext("manager", "_Cancel");
                alert.add_responses(&[(CLOSE, &cancel), (USER, &user_session), (SYSTEM, &system)]);

                alert.set_response_appearance(SYSTEM, adw::ResponseAppearance::Suggested);
                alert.set_response_appearance(USER, adw::ResponseAppearance::Suggested);

                {
                    // let win = app_win_op.clone();
                    alert.connect_response(None, move |_dialog, response| {
                        info!("Response {response}");

                        match response {
                            SYSTEM => func(UnitDBusLevel::System),
                            USER => func(UnitDBusLevel::UserSession),

                            _ => {
                                warn!("Dialog response not handled: {response}");
                            }
                        }
                    });
                }

                alert.present(Some(&app_win_op));
            }
        }
    }
}

fn daemon_reload(
    simple_action: gio::SimpleAction,
    app_win_op: AppWindow,
    dbus_level: UnitDBusLevel,
) {
    glib::spawn_future_local(async move {
        simple_action.set_enabled(false);

        match systemd::runtime().block_on(async move { systemd::daemon_reload(dbus_level).await }) {
            Ok(_) => {
                info!("All units reloaded! {:?}", dbus_level);
                let instance_level = dbus_level.message();

                let instance_level = format!("<b>{}</b>", instance_level);
                let msg = format2!(
                    "Systemd manager configuration reloaded at {} level!",
                    instance_level
                );
                add_toast(&app_win_op, &msg);
            }
            Err(e) => {
                error!("Daemon Reload failed {e:?}");

                let msg = format2!(
                    pgettext("toast", "Daemon Reload failed!\nReason: <red>{}</red>."),
                    e.human_error_type(),
                );
                add_toast(&app_win_op, &msg);
            }
        }
        simple_action.set_enabled(true);
    });
}

fn add_toast(app_window: &AppWindow, toast_msg: &str) {
    app_window.add_toast_message(toast_msg, true, None);
}

fn create_about() -> adw::AboutDialog {
    const VERSION: &str = env!("CARGO_PKG_VERSION");
    const CARGO_PKG_AUTHORS: &str = env!("CARGO_PKG_AUTHORS");
    const CARGO_PKG_DESCRIPTION: &str = env!("CARGO_PKG_DESCRIPTION");

    let authors: Vec<&str> = CARGO_PKG_AUTHORS.split(',').collect();

    let about = adw::AboutDialog::builder()
        .developers(authors.clone())
        .designers(authors)
        .name("About")
        .application_name(APP_TITLE)
        .application_icon(APP_ID)
        .version(VERSION)
        .license_type(gtk::License::Gpl30)
        .comments(CARGO_PKG_DESCRIPTION)
        .website("https://github.com/plrigaux/sysd-manager")
        .issue_url("https://github.com/plrigaux/sysd-manager/issues")
        .artists(["4nyNoob"])
        .translator_credits(
            "John Peter Sa <johnppetersa@gmail.com>
Pierre-Luc Rigaux
Priit Jõerüüt <hwlate@joeruut.com>",
        )
        .debug_info(generate_debug_info())
        .debug_info_filename(format!("debug_info_sysd-manager_{VERSION}.txt"))
        .build();

    #[cfg(feature = "flatpak")]
    about.set_version(&format!("{} (Flatpak)", VERSION));

    #[cfg(feature = "appimage")]
    about.set_version(&format!("{} (AppImage)", VERSION));

    about.add_acknowledgement_section(
        //about dialogue
        Some(&gettext("Thank you for your support")),
        &["AsciiWolf", "Justin Searle", "Damglador", "p-bo"],
    );

    if let Some(release_notes_version) = RELEASE_NOTES_VERSION {
        let date = RELEASE_NOTES_DATE.unwrap_or_default();
        about.set_release_notes_version(&format!("{release_notes_version} {date}"));
    }

    if let Some(release_notes) = RELEASE_NOTES {
        let mut release_notes_out = String::with_capacity(release_notes.len() + 50);
        release_notes_out.push_str(release_notes);
        release_notes_out.push_str("<p>_________________________</p><p>Full release notes:</p><p>https://github.com/plrigaux/sysd-manager/blob/main/CHANGELOG.md</p>");
        about.set_release_notes(&release_notes_out);
    }

    close_window_shortcut(&about);

    about
}

fn generate_debug_info() -> String {
    let mut info = String::new();

    const VERSION: &str = env!("CARGO_PKG_VERSION");

    let version = VERSION.to_string();

    let _ = writeln!(&mut info, "SysD Manager:  {}", version);

    let package_format = cfg_select! {
        feature ="flatpak"=> {"Flatpak"}
        feature="appimage" => {"AppImage"}
        _ => {"Other"}
    };

    let _ = writeln!(&mut info, "Packaging:  {}", package_format);

    let _ = writeln!(&mut info, "\nRunning against:");
    let _ = writeln!(
        &mut info,
        "- Adw: {}.{}.{}",
        adw::major_version(),
        adw::minor_version(),
        adw::micro_version(),
    );

    let _ = writeln!(
        &mut info,
        "- GTK: {}.{}.{}",
        gtk::major_version(),
        gtk::minor_version(),
        gtk::micro_version(),
    );

    {
        let os_name = glib::os_info("NAME").unwrap_or_default();
        let os_version = glib::os_info("VERSION").unwrap_or_default();
        let os_build_id = glib::os_info("BUILD_ID").unwrap_or_default();

        info.push_str("\nSystem:\n");
        let _ = writeln!(&mut info, "- Name: {}", os_name);
        let _ = writeln!(&mut info, "- Version: {}", os_version);
        let _ = writeln!(&mut info, "- Build: {}", os_build_id);
    }

    {
        let (backend, renderer) = get_gtk_info();
        info.push_str("\nGTK:\n");
        let _ = writeln!(&mut info, "- GDK backend: {}", backend);
        let _ = writeln!(&mut info, "- GSK renderer: {}", renderer);
    }

    let desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let session_desktop = env::var("XDG_SESSION_DESKTOP").unwrap_or_default();
    let session_type = env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let lang = env::var("LANG").unwrap_or_default();
    let builder = env::var("INSIDE_GNOME_BUILDER").unwrap_or_default();
    let gtk_debug = env::var("GTK_DEBUG");
    let gtk_theme = env::var("GTK_THEME");
    let adw_debug_color_scheme = env::var("ADW_DEBUG_COLOR_SCHEME");
    let adw_debug_accent_color = env::var("ADW_DEBUG_ACCENT_COLOR");
    let adw_debug_high_contrast = env::var("ADW_DEBUG_HIGH_CONTRAST");
    let adw_disable_portal = env::var("ADW_DISABLE_PORTAL");

    let _ = writeln!(&mut info, "\nEnvironment:");
    let _ = writeln!(&mut info, "- Desktop: {}", desktop);
    let _ = writeln!(
        &mut info,
        "- Session: {} ({})",
        session_desktop, session_type
    );
    let _ = writeln!(&mut info, "- Language: {}", lang);
    let _ = writeln!(&mut info, "- Running inside Builder: {}", builder);

    if let Ok(gtk_debug) = gtk_debug {
        let _ = writeln!(&mut info, "- GTK_DEBUG: {}", gtk_debug);
    }
    if let Ok(gtk_theme) = gtk_theme {
        let _ = writeln!(&mut info, "- GTK_THEME: {}", gtk_theme);
    }
    if let Ok(adw_debug_color_scheme) = adw_debug_color_scheme {
        let _ = writeln!(
            &mut info,
            "- ADW_DEBUG_COLOR_SCHEME: {}",
            adw_debug_color_scheme
        );
    }
    if let Ok(adw_debug_accent_color) = adw_debug_accent_color {
        let _ = writeln!(
            &mut info,
            "- ADW_DEBUG_ACCENT_COLOR: {}",
            adw_debug_accent_color
        );
    }
    if let Ok(adw_debug_high_contrast) = adw_debug_high_contrast {
        let _ = writeln!(
            &mut info,
            "- ADW_DEBUG_HIGH_CONTRAST: {}",
            adw_debug_high_contrast
        );
    }
    if let Ok(adw_disable_portal) = adw_disable_portal {
        let _ = writeln!(&mut info, "- ADW_DISABLE_PORTAL: {}", adw_disable_portal);
    }

    #[cfg(feature = "flatpak")]
    flatpak_info(&mut info);

    let _ = writeln!(&mut info, "\nSettings:");

    let settings = systemd_gui::new_settings();

    if let Some(schema) = settings.settings_schema() {
        let set: BTreeSet<glib::GString> = schema.list_keys().into_iter().collect();
        for key in set {
            let value = settings.value(&key);
            let _ = writeln!(&mut info, "- {}={}", key, value);
        }
    }

    info
}

#[cfg(feature = "flatpak")]
fn flatpak_info(info: &mut String) {
    let key_file = glib::KeyFile::new();
    let Ok(_) = key_file
        .load_from_file("/.flatpak-info", glib::KeyFileFlags::NONE)
        .inspect_err(|err| error!("{:?}", err))
    else {
        return;
    };

    let runtime = key_file
        .string("Application", "runtime")
        .inspect_err(|err| error!("{:?}", err))
        .unwrap_or_default();
    let runtime_commit = key_file
        .string("Instance", "runtime-commit")
        .inspect_err(|err| error!("{:?}", err))
        .unwrap_or_default();
    let arch = key_file
        .string("Instance", "arch")
        .inspect_err(|err| error!("{:?}", err))
        .unwrap_or_default();
    let flatpak_version = key_file
        .string("Instance", "flatpak-version")
        .inspect_err(|err| error!("{:?}", err))
        .unwrap_or_default();

    let _ = writeln!(info, "\nFlatpak:");
    let _ = writeln!(info, "- Runtime: {}", runtime);
    let _ = writeln!(info, "- Runtime commit: {}", runtime_commit);
    let _ = writeln!(info, "- Arch: {}", arch);
    let _ = writeln!(info, "- Flatpak version: {}", flatpak_version);

    let _ = writeln!(
        info,
        "\nFlatpak Info\n-------------------------\n{}\n-------------------------\n",
        key_file.to_data()
    );
}

fn get_gtk_info() -> (String, String) {
    let mut backend = String::new();
    let mut renderer = String::new();

    if let Some(display) = gdk::Display::default() {
        let backend_ = match display.type_().name() {
            "GdkX11Display" => "X11",
            "GdkWaylandDisplay" => "Wayland",
            "GdkBroadwayDisplay" => "Broadway",
            "GdkMacosDisplay" => "macOS",
            back => back,
        };
        backend.push_str(backend_);

        let surface = gdk::Surface::new_toplevel(&display);
        if let Some(gsk_renderer) = gtk::gsk::Renderer::for_surface(&surface) {
            let rend = match gsk_renderer.type_().name() {
                "GskVulkanRenderer" => "Vulkan",
                "GskNglRenderer" => "NGL",
                "GskGLRenderer" => "GL",
                "GskCairoRenderer" => "Cairo",
                rend => rend,
            };
            renderer.push_str(rend);
            gsk_renderer.unrealize(); // GLib-GObject-CRITICAL **: 01:27:13.178: g_object_unref: assertion 'G_IS_OBJECT (object)' failed
        }
        surface.destroy();
    }
    (backend, renderer)
}
