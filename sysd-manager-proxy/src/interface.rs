use base::proxy::{DisEnAbleUnitFiles, DisEnAbleUnitFilesResponse};
use tokio::{sync::OnceCell, time::Instant};
use tracing::{debug, info, warn};
use zbus::{
    Connection, ObjectServer, OwnedObjectPath, fdo, interface, message::Header,
    object_server::SignalEmitter,
};

use crate::{SysDManagerProxy, file, sysdcom};

#[interface(name = "io.github.plrigaux.SysDManager")]
impl SysDManagerProxy {
    pub async fn create_drop_in(
        &mut self,
        #[zbus(header)] header: Header<'_>,
        runtime: bool,
        unit_name: &str,
        file_path: &str,
        content: &str,
    ) -> fdo::Result<()> {
        //self.
        self.check_autorisation(header).await?;

        //   self.get_all(object_server, connection, header, emitter)
        file::create_drop_in(runtime, unit_name, file_path, content).await
    }

    pub async fn save_file(
        &mut self,
        #[zbus(header)] header: Header<'_>,

        file_path: &str,
        content: &str,
    ) -> fdo::Result<u64> {
        info!("Saving file: {}", file_path);
        self.check_autorisation(header).await?;
        file::save(file_path, content).await
    }

    pub async fn create_file(
        &mut self,
        #[zbus(header)] header: Header<'_>,
        file_path: &str,
        content: &str,
    ) -> fdo::Result<u64> {
        info!("Creating file: {}", file_path);
        self.check_autorisation(header).await?;
        file::create(file_path, content).await
    }

    pub async fn my_user_id(&mut self, #[zbus(header)] header: Header<'_>) -> fdo::Result<u32> {
        self.check_autorisation(header).await?;

        let id = unsafe { libc::getegid() };
        info!("ids {}", id);

        Ok(id)
    }

    // "Bye" signal (note: no implementation body).
    #[zbus(signal)]
    async fn bye(signal_emitter: &SignalEmitter<'_>, message: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn hello(signal_emitter: &SignalEmitter<'_>, message: &str) -> zbus::Result<()>;

    pub async fn heart_beat(&mut self) -> fdo::Result<u64> {
        let mut last_heart_beat = self.last_heart_beat.lock().await;
        *last_heart_beat = Instant::now();

        debug!("received heart beat");
        Ok(self.heart_beat_delay)
    }

    // "Quit" method. A method may throw errors.
    async fn quit(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        #[zbus(object_server)] _server: &ObjectServer,
    ) -> fdo::Result<()> {
        let path = hdr.path().unwrap();
        let msg = format!("You are leaving me on the {} path?", path);
        emitter.bye(&msg).await?;

        // Do some asynchronous tasks before quitting..

        Ok(())
    }

    async fn even_ping(
        &mut self,
        #[zbus(header)] header: Header<'_>,
        val: u32,
    ) -> fdo::Result<u32> {
        info!("even_ping {val}");
        self.check_autorisation(header).await?;
        if val.is_multiple_of(2) {
            Ok(val)
        } else {
            Err(fdo::Error::Failed(format!("{val} not even!")))
        }
    }

    async fn start_unit(
        &self,
        #[zbus(header)] header: Header<'_>,
        unit_name: &str,
        mode: &str,
    ) -> fdo::Result<OwnedObjectPath> {
        info!("start_unit {} {:?}", unit_name, mode);

        self.check_autorisation(header).await?;

        let proxy = get_proxy().await?;
        proxy
            .start_unit(unit_name, mode)
            .await
            .inspect_err(|e| warn!("Error while calling clean_unit on sysdbus proxy: {:?}", e))
    }

    async fn stop_unit(
        &self,
        #[zbus(header)] header: Header<'_>,
        unit_name: &str,
        mode: &str,
    ) -> fdo::Result<OwnedObjectPath> {
        info!("stop_unit {} {:?}", unit_name, mode);

        self.check_autorisation(header).await?;

        let proxy = get_proxy().await?;
        proxy
            .stop_unit(unit_name, mode)
            .await
            .inspect_err(|e| warn!("Error while calling clean_unit on sysdbus proxy: {:?}", e))
    }

    async fn restart_unit(
        &self,
        #[zbus(header)] header: Header<'_>,
        unit_name: &str,
        mode: &str,
    ) -> fdo::Result<OwnedObjectPath> {
        info!("restart_unit {} {:?}", unit_name, mode);

        self.check_autorisation(header).await?;

        let proxy = get_proxy().await?;
        proxy
            .restart_unit(unit_name, mode)
            .await
            .inspect_err(|e| warn!("Error while calling clean_unit on sysdbus proxy: {:?}", e))
    }

    async fn reload_unit(
        &self,
        #[zbus(header)] header: Header<'_>,
        unit_name: &str,
        mode: &str,
    ) -> fdo::Result<OwnedObjectPath> {
        info!("reload_unit {} {:?}", unit_name, mode);

        self.check_autorisation(header).await?;

        let proxy = get_proxy().await?;
        proxy
            .reload_unit(unit_name, mode)
            .await
            .inspect_err(|e| warn!("Error while calling clean_unit on sysdbus proxy: {:?}", e))
    }

    async fn clean_unit(
        &self,
        #[zbus(header)] header: Header<'_>,

        unit_name: &str,
        what: Vec<&str>,
    ) -> fdo::Result<()> {
        info!("clean_unit {} {:?}", unit_name, what);

        self.check_autorisation(header).await?;

        let proxy = get_proxy().await?;
        proxy
            .clean_unit(unit_name, &what)
            .await
            .inspect_err(|e| warn!("Error while calling clean_unit on sysdbus proxy: {:?}", e))
    }

    async fn freeze_unit(
        &self,
        #[zbus(header)] header: Header<'_>,
        unit_name: &str,
    ) -> fdo::Result<()> {
        info!("freeze_unit {}", unit_name);
        self.check_autorisation(header).await?;

        let proxy = get_proxy().await?;
        proxy
            .freeze_unit(unit_name)
            .await
            .inspect_err(|e| warn!("Error while calling freeze_unit on sysdbus proxy: {:?}", e))
    }

    async fn thaw_unit(
        &self,
        #[zbus(header)] header: Header<'_>,
        unit_name: &str,
    ) -> fdo::Result<()> {
        info!("thaw_unit {}", unit_name);
        self.check_autorisation(header).await?;

        let proxy = get_proxy().await?;
        proxy
            .thaw_unit(unit_name)
            .await
            .inspect_err(|e| warn!("Error while calling thaw_unit on sysdbus proxy: {:?}", e))
    }

    async fn revert_unit_files(
        &self,
        #[zbus(header)] header: Header<'_>,
        file_names: Vec<String>,
    ) -> fdo::Result<Vec<DisEnAbleUnitFiles>> {
        info!("Revert_unit_files  {:?}", file_names);

        let proxy: &sysdcom::SysDManagerComLinkProxy<'_> = get_proxy().await?;

        debug!("Proxy {:?}", proxy);
        self.check_autorisation(header).await?;
        debug!("Polkit autorized");
        match proxy.revert_unit_files(&file_names).await {
            Ok(vec) => {
                info!("revert_unit_files {:?} --> {:?}", file_names, vec);
                Ok(vec)
            }
            Err(err) => {
                warn!(
                    "Error while calling revert_unit_files on sysdbus proxy: {:?}",
                    err
                );
                Err(err)
            }
        }
    }

    async fn reload(&self, #[zbus(header)] header: Header<'_>) -> fdo::Result<()> {
        info!("Reload");
        let proxy: &sysdcom::SysDManagerComLinkProxy<'_> = get_proxy().await?;
        self.check_autorisation(header).await?;
        debug!("Polkit autorized");
        proxy
            .reload()
            .await
            .inspect_err(|e| warn!("Error while calling reload on sysdbus proxy: {:?}", e))
    }

    async fn delete_file(
        &self,
        #[zbus(header)] header: Header<'_>,

        file_path: &str,
    ) -> fdo::Result<()> {
        info!("Delete file: {}", file_path);
        self.check_autorisation(header).await?;
        debug!("Polkit autorized");
        file::delete(file_path).await
    }

    async fn enable_unit_files_with_flags(
        &self,
        #[zbus(header)] header: Header<'_>,
        unit_files: Vec<&str>,
        flags: u64,
    ) -> fdo::Result<DisEnAbleUnitFilesResponse> {
        info!(
            "enable_unit_files_with_flags {:?} flags {}",
            unit_files, flags
        );
        self.check_autorisation(header).await?;

        let proxy = get_proxy().await?;
        proxy
            .enable_unit_files_with_flags(&unit_files, flags)
            .await
            .inspect_err(|e| {
                warn!(
                    "Error while calling disable_unit_files_with_flags on sysdbus proxy: {:?}",
                    e
                )
            })
    }

    async fn disable_unit_files_with_flags_and_install_info(
        &self,
        #[zbus(header)] header: Header<'_>,
        unit_files: Vec<&str>,
        flags: u64,
    ) -> fdo::Result<DisEnAbleUnitFilesResponse> {
        info!(
            "disable_unit_files_with_flags {:?} flags {}",
            unit_files, flags
        );
        self.check_autorisation(header).await?;

        let proxy = get_proxy().await?;
        proxy
            .disable_unit_files_with_flags_and_install_info(&unit_files, flags)
            .await
            .inspect_err(|e| {
                warn!(
                    "Error while calling disable_unit_files_with_flags on sysdbus proxy: {:?}",
                    e
                )
            })
    }

    async fn reset_failed(&self, #[zbus(header)] header: Header<'_>) -> fdo::Result<()> {
        info!("Reset Failed all units");
        let proxy: &sysdcom::SysDManagerComLinkProxy<'_> = get_proxy().await?;
        self.check_autorisation(header).await?;
        debug!("Polkit autorized");
        proxy
            .reload()
            .await
            .inspect_err(|e| warn!("Error while calling reset failed on sysdbus proxy: {:?}", e))
    }

    async fn reset_failed_unit(
        &self,
        #[zbus(header)] header: Header<'_>,
        unit_name: &str,
    ) -> fdo::Result<()> {
        info!("Reset Failed Unit: {}", unit_name);
        let proxy: &sysdcom::SysDManagerComLinkProxy<'_> = get_proxy().await?;
        self.check_autorisation(header).await?;
        debug!("Polkit autorized");
        proxy.reset_failed_unit(unit_name).await.inspect_err(|e| {
            warn!(
                "Error while calling reset failed unit on sysdbus proxy: {:?}",
                e
            )
        })
    }

    async fn set_log_level(
        &self,
        #[zbus(header)] header: Header<'_>,
        log_level: &str,
    ) -> fdo::Result<()> {
        info!("Set Log Level: {}", log_level);
        let proxy: &sysdcom::SysDManagerComLinkProxy<'_> = get_proxy().await?;
        self.check_autorisation(header).await?;
        debug!("Polkit autorized");
        proxy
            .set_log_level(log_level)
            .await
            .inspect_err(|e| warn!("Error while calling set_log_level: {:?}", e))
    }

    async fn set_log_target(
        &self,
        #[zbus(header)] header: Header<'_>,
        log_target: &str,
    ) -> fdo::Result<()> {
        info!("Set Log Target: {}", log_target);
        let proxy: &sysdcom::SysDManagerComLinkProxy<'_> = get_proxy().await?;
        self.check_autorisation(header).await?;
        debug!("Polkit autorized");
        proxy
            .set_log_target(log_target)
            .await
            .inspect_err(|e| warn!("Error while calling set_log_target: {:?}", e))
    }

    async fn set_environment(
        &self,
        #[zbus(header)] header: Header<'_>,
        assignments: &[&str],
    ) -> fdo::Result<()> {
        info!("Setting Environment {:?}", assignments);
        let proxy: &sysdcom::SysDManagerComLinkProxy<'_> = get_proxy().await?;
        self.check_autorisation(header).await?;
        debug!("Polkit autorized");
        proxy
            .set_environment(assignments)
            .await
            .inspect_err(|e| warn!("Error while calling set_environment: {:?}", e))
    }

    pub async fn unset_environment(
        &self,
        #[zbus(header)] header: Header<'_>,
        names: &[&str],
    ) -> fdo::Result<()> {
        info!("Unsetting Environment {:?}", names);
        let proxy: &sysdcom::SysDManagerComLinkProxy<'_> = get_proxy().await?;
        self.check_autorisation(header).await?;
        debug!("Polkit autorized");
        proxy
            .unset_environment(names)
            .await
            .inspect_err(|e| warn!("Error while calling unset_environment: {:?}", e))
    }

    pub async fn unset_and_set_environment(
        &self,
        #[zbus(header)] header: Header<'_>,
        names: &[&str],
        assignments: &[&str],
    ) -> fdo::Result<()> {
        info!(
            "Unsetting and Setting Environment {:?} {:?}",
            assignments, names
        );
        let proxy: &sysdcom::SysDManagerComLinkProxy<'_> = get_proxy().await?;
        self.check_autorisation(header).await?;
        debug!("Polkit autorized");
        proxy
            .unset_and_set_environment(names, assignments)
            .await
            .inspect_err(|e| warn!("Error while calling unset_and_set_environment: {:?}", e))
    }
}

async fn get_proxy() -> Result<&'static sysdcom::SysDManagerComLinkProxy<'static>, zbus::Error> {
    system_proxy().await //Only system cause the proxy runs at root so no session
}

static SYS_PROXY: OnceCell<sysdcom::SysDManagerComLinkProxy> = OnceCell::const_new();

async fn system_proxy() -> Result<&'static sysdcom::SysDManagerComLinkProxy<'static>, zbus::Error> {
    SYS_PROXY
        .get_or_try_init(
            async || -> Result<sysdcom::SysDManagerComLinkProxy, zbus::Error> {
                let connection = Connection::system().await?;
                let proxy = sysdcom::SysDManagerComLinkProxy::builder(&connection)
                    .build()
                    .await?;
                Ok(proxy)
            },
        )
        .await
}
