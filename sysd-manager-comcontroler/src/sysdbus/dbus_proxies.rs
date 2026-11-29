use std::collections::HashMap;

use crate::{
    data::ListedLoadedUnit,
    errors::SystemdErrors,
    sysdbus::{ListedUnitFile, get_connection},
};
use base::{
    enums::UnitDBusLevel,
    proxy::{DisEnAbleUnitFiles, DisEnAbleUnitFilesResponse, QueuedJobs},
};
use tokio::sync::OnceCell;
use zbus::{OwnedObjectPath, OwnedVariant, fdo, proxy};

#[proxy(
    interface = "org.freedesktop.DBus.Properties",
    default_service = "org.freedesktop.systemd1"
)]
pub(crate) trait ZProperties {
    fn get(&self, interface: &str, property_name: &str) -> Result<OwnedVariant, zbus::Error>;

    fn get_all(&self, interface: &str) -> Result<HashMap<String, OwnedVariant>, zbus::Error>;
}

#[proxy(
    interface = "org.freedesktop.systemd1.Unit",
    default_service = "org.freedesktop.systemd1"
)]
pub(crate) trait ZUnitInfo {
    #[zbus(property)]
    fn id(&self) -> Result<String, zbus::Error>;

    #[zbus(property)]
    fn description(&self) -> Result<String, zbus::Error>;

    #[zbus(property)]
    fn load_state(&self) -> Result<String, zbus::Error>;

    #[zbus(property)]
    fn active_state(&self) -> Result<String, zbus::Error>;

    #[zbus(property)]
    fn sub_state(&self) -> Result<String, zbus::Error>;

    #[zbus(property)]
    fn following(&self) -> Result<String, zbus::Error>;

    #[zbus(property)]
    fn fragment_path(&self) -> Result<String, zbus::Error>;

    #[zbus(property)]
    fn unit_file_state(&self) -> Result<String, zbus::Error>;

    #[zbus(property)]
    fn unit_file_preset(&self) -> Result<String, zbus::Error>;

    #[zbus(property)]
    fn drop_in_paths(&self) -> fdo::Result<Vec<String>>;

    fn stop(&self, mode: &str) -> Result<OwnedObjectPath, zbus::Error>;
}

#[proxy(
    default_service = "org.freedesktop.systemd1",
    default_path = "/org/freedesktop/systemd1",
    interface = "org.freedesktop.systemd1.Manager"
)]
pub(crate) trait Systemd1Manager {
    // Defines signature for D-Bus signal named `JobNew`
    #[zbus(signal)]
    fn unit_new(&self, id: String, unit: OwnedObjectPath) -> zbus::Result<()>;

    #[zbus(signal)]
    fn unit_removed(&self, id: String, unit: OwnedObjectPath) -> zbus::Result<()>;

    // Defines signature for D-Bus signal named `JobNew`
    #[zbus(signal)]
    fn job_new(&self, id: u32, job: OwnedObjectPath, unit: String) -> zbus::Result<()>;

    #[zbus(signal)]
    fn job_removed(
        &self,
        id: u32,
        job: OwnedObjectPath,
        unit: String,
        result: String,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    fn startup_finished(
        &self,
        firmware: u64,
        loader: u64,
        kernel: u64,
        initrd: u64,
        userspace: u64,
        total: u64,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    fn unit_files_changed(&self) -> zbus::Result<()>;

    #[zbus(signal)]
    fn reloading(&self, active: bool) -> zbus::Result<()>;

    #[zbus(allow_interactive_auth)]
    fn reload(&self) -> fdo::Result<()>;

    fn clean_unit(&self, unit_name: &str, what: &[&str]) -> zbus::Result<()>;
    fn freeze_unit(&self, unit_name: &str) -> fdo::Result<()>;
    fn thaw_unit(&self, unit_name: &str) -> fdo::Result<()>;

    #[zbus(allow_interactive_auth)]
    fn start_unit(&self, unit_name: &str, mode: &str) -> fdo::Result<OwnedObjectPath>;

    #[zbus(allow_interactive_auth)]
    fn stop_unit(&self, unit_name: &str, mode: &str) -> fdo::Result<OwnedObjectPath>;

    #[zbus(allow_interactive_auth)]
    fn restart_unit(&self, unit_name: &str, mode: &str) -> fdo::Result<OwnedObjectPath>;

    #[zbus(allow_interactive_auth)]
    fn reload_unit(&self, unit_name: &str, mode: &str) -> fdo::Result<OwnedObjectPath>;

    ///returns an array with all currently queued jobs.
    fn list_jobs(&self) -> fdo::Result<QueuedJobs>;

    fn create_drop_in(
        &mut self,
        runtime: bool,
        unit_name: &str,
        file_name: &str,
        content: &str,
    ) -> fdo::Result<()>;
    fn save_file(&mut self, file_name: &str, content: &str) -> fdo::Result<u64>;

    #[zbus(allow_interactive_auth)]
    fn revert_unit_files(&self, file_names: &[&str]) -> fdo::Result<Vec<DisEnAbleUnitFiles>>;

    #[zbus(allow_interactive_auth)]
    fn enable_unit_files_with_flags(
        &self,
        files: &[&str],
        flags: u64,
    ) -> fdo::Result<DisEnAbleUnitFilesResponse>;

    #[zbus(allow_interactive_auth)]
    fn disable_unit_files_with_flags_and_install_info(
        &self,
        files: &[&str],
        flags: u64,
    ) -> fdo::Result<DisEnAbleUnitFilesResponse>;

    fn list_units(&self) -> Result<Vec<ListedLoadedUnit>, zbus::Error>;
    fn list_units_filtered(&self, states: &[&str]) -> Result<Vec<ListedLoadedUnit>, zbus::Error>;
    fn list_units_by_patterns(
        &self,
        states: &[&str],
        patterns: &[&str],
    ) -> Result<Vec<ListedLoadedUnit>, zbus::Error>;
    fn list_units_by_names(&self, names: &[&str]) -> Result<Vec<ListedLoadedUnit>, zbus::Error>;
    fn list_unit_files(&self) -> Result<Vec<ListedUnitFile>, zbus::Error>;
    fn list_unit_files_by_patterns(
        &self,
        states: &[&str],
        patterns: &[&str],
    ) -> Result<Vec<ListedUnitFile>, zbus::Error>;

    fn get_unit_file_state(&self, file: &str) -> Result<String, zbus::Error>;

    fn subscribe(&self) -> Result<(), zbus::Error>;
    fn unsubscribe(&self) -> Result<(), zbus::Error>;
    fn reset_failed_unit(&self, unit_name: &str) -> fdo::Result<()>;
    fn reset_failed(&self) -> fdo::Result<()>;

    #[zbus(property)]
    fn set_log_level(&self, log_level: &str) -> fdo::Result<()>;

    #[zbus(property)]
    fn log_level(&self) -> fdo::Result<String>;

    #[zbus(property)]
    fn set_log_target(&self, log_target: &str) -> fdo::Result<()>;

    #[zbus(property)]
    fn log_target(&self) -> fdo::Result<String>;

    fn set_environment(&self, assignments: &[&str]) -> fdo::Result<()>;
    fn unset_environment(&self, names: &[&str]) -> fdo::Result<()>;
    fn unset_and_set_environment(&self, names: &[&str], assignments: &[&str]) -> fdo::Result<()>;
}

static SYSTEM_MANAGER: OnceCell<Systemd1ManagerProxy> = OnceCell::const_new();
static SYSTEM_MANAGER_USER_SESSION: OnceCell<Systemd1ManagerProxy> = OnceCell::const_new();

pub async fn systemd_manager_async(
    level: UnitDBusLevel,
) -> Result<&'static Systemd1ManagerProxy<'static>, SystemdErrors> {
    match level {
        UnitDBusLevel::System | UnitDBusLevel::Both => systemd_manager_system_async().await,
        UnitDBusLevel::UserSession => systemd_manager_user_session_async().await,
    }
}

pub(crate) async fn systemd_manager_user_session_async()
-> Result<&'static Systemd1ManagerProxy<'static>, SystemdErrors> {
    SYSTEM_MANAGER_USER_SESSION
        .get_or_try_init(async || -> Result<Systemd1ManagerProxy, SystemdErrors> {
            let conn = get_connection(UnitDBusLevel::UserSession).await?;
            let proxy = Systemd1ManagerProxy::builder(&conn).build().await?;
            Ok(proxy)
        })
        .await
}

pub(crate) async fn systemd_manager_system_async()
-> Result<&'static Systemd1ManagerProxy<'static>, SystemdErrors> {
    SYSTEM_MANAGER
        .get_or_try_init(async || -> Result<Systemd1ManagerProxy, SystemdErrors> {
            let conn = get_connection(UnitDBusLevel::System).await?;
            let proxy = Systemd1ManagerProxy::builder(&conn).build().await?;
            Ok(proxy)
        })
        .await
}
