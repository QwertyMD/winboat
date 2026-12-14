use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::config::{save_config, AppConfig, DisplayAdapter};
use crate::constants::{guest_token_path, oem_dir, oem_iso_path, winboat_dir};
use crate::guest::guest_health_sync;
use crate::qemu::iso::build_iso_from_dir;
use crate::qemu::QemuManager;
use crate::specs::find_ovmf_paths;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallConfiguration {
    pub windows_version: String,
    pub windows_language: String,
    pub cpu_cores: u32,
    pub ram_gb: u32,
    pub install_folder: String,
    pub disk_space_gb: u32,
    pub username: String,
    pub password: String,
    pub windows_iso_path: Option<String>,
    pub virtio_iso_path: Option<String>,
    pub existing_disk_path: Option<String>,
    pub shared_folder_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgressEvent {
    pub state: String,
    pub message: String,
}

fn emit_progress(app: &AppHandle, state: &str, message: &str) {
    let _ = app.emit(
        "install-progress",
        InstallProgressEvent {
            state: state.to_string(),
            message: message.to_string(),
        },
    );
}

pub fn resolve_guest_server_dist_dir(app: &AppHandle) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            candidates.push(exe_dir.join("guest_server"));
        }
    }
    let data_home = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("/tmp"))
                .join(".local")
                .join("share")
        });
    candidates.push(data_home.join("winboat").join("guest_server"));
    if let Ok(res) = app.path().resource_dir() {
        candidates.push(res.join("guest_server"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("guest_server").join("dist"));
        candidates.push(cwd.join("..").join("guest_server").join("dist"));
    }
    candidates.into_iter().find(|p| p.join("oem").exists())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("Failed creating {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("Failed reading {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path)
                .map_err(|e| format!("Failed copying {}: {e}", src_path.display()))?;
        }
    }
    Ok(())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn build_autounattend_xml(username: &str, password: &str, use_virtio: bool) -> String {
    let user = xml_escape(username);
    let pass = xml_escape(password);
    let driver_block = if use_virtio {
        r#"        <component name="Microsoft-Windows-PnpCustomizationsWinPE" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
            <DriverPaths>
                <PathAndCredentials wcm:action="add" wcm:keyValue="1"><Path>D:\</Path></PathAndCredentials>
                <PathAndCredentials wcm:action="add" wcm:keyValue="2"><Path>E:\</Path></PathAndCredentials>
                <PathAndCredentials wcm:action="add" wcm:keyValue="3"><Path>F:\</Path></PathAndCredentials>
            </DriverPaths>
        </component>"#
    } else {
        ""
    };

    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend">
    <settings pass="windowsPE">
        <component name="Microsoft-Windows-International-Core-WinPE" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
            <SetupUILanguage><UILanguage>en-US</UILanguage></SetupUILanguage>
            <InputLocale>0409:00000409</InputLocale>
            <SystemLocale>en-US</SystemLocale>
            <UILanguage>en-US</UILanguage>
            <UserLocale>en-US</UserLocale>
        </component>
{driver_block}
        <component name="Microsoft-Windows-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
            <RunSynchronous>
                <RunSynchronousCommand wcm:action="add"><Order>1</Order><Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassTPMCheck /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
                <RunSynchronousCommand wcm:action="add"><Order>2</Order><Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassSecureBootCheck /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
                <RunSynchronousCommand wcm:action="add"><Order>3</Order><Path>reg add HKLM\SYSTEM\Setup\LabConfig /v BypassRAMCheck /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
            </RunSynchronous>
            <DiskConfiguration>
                <Disk wcm:action="add">
                    <DiskID>0</DiskID>
                    <WillWipeDisk>true</WillWipeDisk>
                    <CreatePartitions>
                        <CreatePartition wcm:action="add"><Order>1</Order><Type>EFI</Type><Size>260</Size></CreatePartition>
                        <CreatePartition wcm:action="add"><Order>2</Order><Type>MSR</Type><Size>128</Size></CreatePartition>
                        <CreatePartition wcm:action="add"><Order>3</Order><Type>Primary</Type><Extend>true</Extend></CreatePartition>
                    </CreatePartitions>
                    <ModifyPartitions>
                        <ModifyPartition wcm:action="add"><Order>1</Order><PartitionID>1</PartitionID><Format>FAT32</Format><Label>System</Label></ModifyPartition>
                        <ModifyPartition wcm:action="add"><Order>2</Order><PartitionID>3</PartitionID><Format>NTFS</Format><Label>Windows</Label><Letter>C</Letter></ModifyPartition>
                    </ModifyPartitions>
                </Disk>
            </DiskConfiguration>
            <ImageInstall>
                <OSImage>
                    <InstallTo><DiskID>0</DiskID><PartitionID>3</PartitionID></InstallTo>
                    <WillShowUI>OnError</WillShowUI>
                </OSImage>
            </ImageInstall>
            <UserData>
                <AcceptEula>true</AcceptEula>
                <ProductKey><Key></Key><WillShowUI>Never</WillShowUI></ProductKey>
            </UserData>
        </component>
    </settings>
    <settings pass="specialize">
        <component name="Microsoft-Windows-Deployment" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS">
            <RunSynchronous>
                <RunSynchronousCommand wcm:action="add"><Order>1</Order><Path>reg add HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\OOBE /v BypassNRO /t REG_DWORD /d 1 /f</Path></RunSynchronousCommand>
            </RunSynchronous>
        </component>
    </settings>
    <settings pass="oobeSystem">
        <component name="Microsoft-Windows-Shell-Setup" processorArchitecture="amd64" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
            <OOBE>
                <HideEULAPage>true</HideEULAPage>
                <HideLocalAccountScreen>true</HideLocalAccountScreen>
                <HideOEMRegistrationScreen>true</HideOEMRegistrationScreen>
                <HideOnlineAccountScreens>true</HideOnlineAccountScreens>
                <HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE>
                <ProtectYourPC>3</ProtectYourPC>
            </OOBE>
            <UserAccounts>
                <LocalAccounts>
                    <LocalAccount wcm:action="add">
                        <Name>{user}</Name>
                        <Group>Administrators</Group>
                        <Password><Value>{pass}</Value><PlainText>true</PlainText></Password>
                    </LocalAccount>
                </LocalAccounts>
            </UserAccounts>
            <AutoLogon>
                <Enabled>true</Enabled>
                <LogonCount>1</LogonCount>
                <Username>{user}</Username>
                <Password><Value>{pass}</Value><PlainText>true</PlainText></Password>
            </AutoLogon>
            <FirstLogonCommands>
                <SynchronousCommand wcm:action="add">
                    <Order>1</Order>
                    <Description>Install WinBoat Guest Server</Description>
                    <CommandLine>powershell -NoProfile -ExecutionPolicy Bypass -Command "Get-PSDrive -PSProvider FileSystem | ForEach-Object {{ $p = Join-Path $_.Root 'oem\install.bat'; if (Test-Path $p) {{ New-Item -ItemType Directory -Force -Path 'C:\OEM' | Out-Null; Copy-Item -Recurse -Force (Join-Path $_.Root 'oem\*') 'C:\OEM\'; cmd /c 'C:\OEM\install.bat' }} }}"</CommandLine>
                </SynchronousCommand>
            </FirstLogonCommands>
        </component>
    </settings>
</unattend>"#
    )
}

pub async fn run_installation(
    app: AppHandle,
    qemu_mgr: Arc<QemuManager>,
    config_lock: Arc<tokio::sync::RwLock<AppConfig>>,
    install_cfg: InstallConfiguration,
) -> Result<(), String> {
    emit_progress(&app, "Preparing", "Preparing installation environment...");

    let wb_dir = winboat_dir();
    fs::create_dir_all(&wb_dir).map_err(|e| format!("Failed creating WinBoat dir: {e}"))?;
    let install_dir = PathBuf::from(&install_cfg.install_folder);
    fs::create_dir_all(&install_dir)
        .map_err(|e| format!("Failed creating install folder: {e}"))?;

    let (_, vars_tmpl) = find_ovmf_paths();
    let vars_tmpl = vars_tmpl.ok_or_else(|| "OVMF_VARS firmware template not found on host".to_string())?;
    let ovmf_vars_dest = install_dir.join("OVMF_VARS.fd");
    if !ovmf_vars_dest.exists() {
        fs::copy(&vars_tmpl, &ovmf_vars_dest)
            .map_err(|e| format!("Failed copying OVMF_VARS: {e}"))?;
    }

    emit_progress(&app, "Creating OEM Assets", "Generating guest token and OEM payload...");
    let oem_dst = oem_dir();
    fs::create_dir_all(&oem_dst).map_err(|e| format!("Failed creating OEM dir: {e}"))?;
    if let Some(dist_dir) = resolve_guest_server_dist_dir(&app) {
        copy_dir_recursive(&dist_dir.join("oem"), &oem_dst)?;
    }

    let token = uuid::Uuid::new_v4().to_string();
    fs::write(guest_token_path(), &token).map_err(|e| format!("Failed writing guest_token: {e}"))?;
    fs::write(oem_dst.join("guest_token"), &token)
        .map_err(|e| format!("Failed writing OEM guest_token: {e}"))?;

    let use_virtio = install_cfg.virtio_iso_path.as_ref().is_some_and(|p| !p.trim().is_empty());

    if let Some(ref existing) = install_cfg.existing_disk_path {
        if !existing.trim().is_empty() {
            let ext = Path::new(existing)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("qcow2")
                .to_ascii_lowercase();
            let fmt = if ext == "img" || ext == "raw" {
                "raw"
            } else {
                "qcow2"
            };

            let mut cfg = config_lock.write().await;
            cfg.vm.installed = true;
            cfg.vm.install_completed = true;
            cfg.vm.install_folder = install_cfg.install_folder.clone();
            cfg.vm.disk_path = existing.clone();
            cfg.vm.disk_format = fmt.to_string();
            cfg.vm.windows_version = install_cfg.windows_version;
            cfg.vm.windows_language = install_cfg.windows_language;
            cfg.vm.cpu_cores = install_cfg.cpu_cores;
            cfg.vm.ram_gb = install_cfg.ram_gb;
            cfg.vm.disk_space_gb = install_cfg.disk_space_gb;
            cfg.vm.username = install_cfg.username;
            cfg.vm.password = install_cfg.password;
            cfg.vm.shared_folder_enabled = install_cfg.shared_folder_path.is_some();
            cfg.vm.shared_folder_path = install_cfg.shared_folder_path.unwrap_or_default();
            cfg.vm.use_virtio = use_virtio;
            cfg.vm.display_adapter = DisplayAdapter::Virtio;
            save_config(&cfg)?;

            emit_progress(&app, "Completed", "Existing VM disk imported.");
            return Ok(());
        }
    }

    let win_iso = install_cfg
        .windows_iso_path
        .as_ref()
        .filter(|p| !p.trim().is_empty())
        .ok_or_else(|| "Windows ISO path is required for fresh installation".to_string())?
        .clone();

    emit_progress(&app, "Creating Disk", "Creating virtual qcow2 disk image...");
    let disk_path = install_dir.join("windows.qcow2");
    if !disk_path.exists() {
        let out = Command::new("qemu-img")
            .args([
                "create",
                "-f",
                "qcow2",
                &disk_path.to_string_lossy(),
                &format!("{}G", install_cfg.disk_space_gb),
            ])
            .output()
            .map_err(|e| format!("Failed running qemu-img: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "qemu-img failed: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
    }

    emit_progress(&app, "Creating OEM ISO", "Building unattended Windows OEM ISO...");
    let iso_root = wb_dir.join("oem_iso_root");
    let _ = fs::remove_dir_all(&iso_root);
    fs::create_dir_all(iso_root.join("oem")).map_err(|e| e.to_string())?;
    copy_dir_recursive(&oem_dst, &iso_root.join("oem"))?;
    let xml = build_autounattend_xml(&install_cfg.username, &install_cfg.password, use_virtio);
    fs::write(iso_root.join("autounattend.xml"), xml).map_err(|e| e.to_string())?;
    build_iso_from_dir(&iso_root, &oem_iso_path(), "WINBOAT_OEM")?;

    {
        let mut cfg = config_lock.write().await;
        cfg.vm.installed = true;
        cfg.vm.install_completed = false;
        cfg.vm.install_folder = install_cfg.install_folder.clone();
        cfg.vm.disk_path = disk_path.to_string_lossy().to_string();
        cfg.vm.disk_format = "qcow2".to_string();
        cfg.vm.windows_version = install_cfg.windows_version;
        cfg.vm.windows_language = install_cfg.windows_language;
        cfg.vm.cpu_cores = install_cfg.cpu_cores;
        cfg.vm.ram_gb = install_cfg.ram_gb;
        cfg.vm.disk_space_gb = install_cfg.disk_space_gb;
        cfg.vm.username = install_cfg.username;
        cfg.vm.password = install_cfg.password;
        cfg.vm.shared_folder_enabled = install_cfg.shared_folder_path.is_some();
        cfg.vm.shared_folder_path = install_cfg.shared_folder_path.unwrap_or_default();
        cfg.vm.use_virtio = use_virtio;
        cfg.vm.windows_iso_path = Some(win_iso);
        cfg.vm.virtio_iso_path = install_cfg.virtio_iso_path;
        save_config(&cfg)?;
    }

    emit_progress(&app, "Starting VM", "Booting Windows installer in QEMU/KVM...");
    {
        let cfg = config_lock.read().await.clone();
        qemu_mgr.start_vm(&cfg, true).await?;
    }

    emit_progress(
        &app,
        "Installing Windows",
        "Waiting for Windows setup and WinBoat Guest Server to come online (open VNC Console to watch progress)...",
    );

    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let online = tokio::task::spawn_blocking(guest_health_sync)
            .await
            .unwrap_or(false);
        if online {
            let mut cfg = config_lock.write().await;
            cfg.vm.install_completed = true;
            cfg.vm.windows_iso_path = None;
            save_config(&cfg)?;
            emit_progress(&app, "Completed", "Windows installation completed and Guest API is online!");
            return Ok(());
        }
        let status = qemu_mgr.get_status().await;
        if status == crate::qemu::VmStatus::Stopped {
            return Err("QEMU exited before Guest API became online. Check qemu.log.".to_string());
        }
    }
}
