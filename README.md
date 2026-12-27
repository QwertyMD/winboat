# WinBoat — Dynamic Windows Desktop on Linux

WinBoat runs a direct **Windows Desktop** on Linux via **QEMU/KVM** (OVMF UEFI + TPM 2.0), **FreeRDP 3**, and **VNC** — with **dynamic host-shared CPU, memory, storage, and GPU** (no app listing, no RemoteApp bloat, and no VFIO GPU locking).

---

## What Changed

- **Direct Windows Desktop & VNC only**: Removed the Apps tab, custom apps, app icons, and RemoteApp plumbing. Launch **Desktop (FreeRDP)** or **VNC** directly from **Home**.
- **Dynamic Host-Shared CPU**: Exposes all host logical threads through KVM. On hybrid CPUs (such as Intel P/E cores) the first vCPUs, which Windows fills first, run on the performance cores and the rest on the efficiency cores, so games and heavy web pages do not stutter on slow cores.
- **Dynamic Host-Shared Memory**: Uses `memory-backend-memfd` + `virtio-balloon-pci` (`deflate-on-oom=on`, `free-page-reporting=on`) and an automatic QMP balloon controller that expands RAM on demand up to a safe ceiling and returns idle memory back to Linux.
- **Dynamic Thin-Provisioned Storage**: Sparse `qcow2` (default 256 GiB virtual ceiling on fresh installs, NVMe bus) with `discard=unmap,detect-zeroes=unmap`. Live host-size tracking, one-click **Reclaim (TRIM)**, **+64 GB** expansion, and auto-grow when C: reaches 90% full. Existing VMs keep their boot controller (`virtio-blk` / `ahci`) automatically.
- **Shared Dynamic GPU (Zero Passthrough Lock)**: Powered by the **Guesthouse GPU-PV** runtime. Windows uses the stock NVIDIA 617.42 driver on your NVIDIA GPU while Linux keeps using the same card, and the desktop opens in a zero-copy viewer that follows your monitor's resolution and refresh rate. Needs an NVIDIA GPU.
- **Shared Clipboard**: Copy and paste text both ways between Linux and Windows in the shared GPU desktop as well as in FreeRDP. WinBoat sets it up in Windows by itself within about a minute of a VM start.

---

## Install (Arch / CachyOS)

```bash
curl -fsSL https://raw.githubusercontent.com/QwertyMD/winboat/main/install.sh | bash -s -- --deps --shared-gpu
```

Or install only the binary (you can click **Install Shared GPU Runtime** inside the app later):

```bash
curl -fsSL https://raw.githubusercontent.com/QwertyMD/winboat/main/install.sh | bash
```

---

## Enabling the Shared GPU Inside Windows

1. Launch **WinBoat** and make sure **Shared GPU Runtime** is installed (from **Home** or **Configuration**).
2. WinBoat builds `winboat-drivers.iso` with the NVIDIA driver and the Guesthouse display driver, and attaches it to the VM.
3. Start the VM (after a fresh Windows install, restart it once from **Home**).
4. In Windows, open the **WINBOAT_DRV** disc and double-click **`install-drivers.bat`**.
5. WinBoat notices when the drivers are in. Click **Restart VM** on **Home** to finish. The disc is not attached any more after that.

**If the clipboard does not work in the shared GPU desktop:** WinBoat v0.11.0 left out some of the runtime's files. **Configuration** says so when that is the case; click **Reinstall Runtime** there and restart the VM.

> **Note:** The display driver uses Windows test signing (`testsigning on`), so WinBoat uses OVMF without Secure Boot when the shared GPU is enabled.

> **License:** Guesthouse is a separate project under the RUXN Personal Use License 1.1. It is free for personal, non-commercial use only. Read the `LICENSE` file in the runtime folder before using it for anything else.

---

## Uninstall

```bash
curl -fsSL https://raw.githubusercontent.com/QwertyMD/winboat/main/uninstall.sh | bash
```

- Keep your Windows VM disk:
  ```bash
  curl -fsSL https://raw.githubusercontent.com/QwertyMD/winboat/main/uninstall.sh | bash -s -- --keep-vm
  ```
- Remove any legacy `/etc` VFIO/memlock rules from older WinBoat versions:
  ```bash
  curl -fsSL https://raw.githubusercontent.com/QwertyMD/winboat/main/uninstall.sh | bash -s -- --purge-system
  ```
