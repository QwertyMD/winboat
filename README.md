# WinBoat — Dynamic Windows Desktop on Linux

WinBoat runs a direct **Windows Desktop** on Linux via **QEMU/KVM** (OVMF UEFI + TPM 2.0), **FreeRDP 3**, and **VNC** — with **dynamic host-shared CPU, memory, storage, and GPU** (no app listing, no RemoteApp bloat, and no VFIO GPU locking).

---

## What Changed

- **Direct Windows Desktop & VNC only**: Removed the Apps tab, custom apps, app icons, and RemoteApp plumbing. Launch **Desktop (FreeRDP)** or **VNC** directly from **Home**.
- **Dynamic Host-Shared CPU**: Exposes all host logical threads via the KVM scheduler with zero core pinning, plus live priority adjustment (`Low` / `Balanced` / `High`) via a systemd user scope (`CPUWeight`).
- **Dynamic Host-Shared Memory**: Uses `memory-backend-memfd` + `virtio-balloon-pci` (`deflate-on-oom=on`, `free-page-reporting=on`) and an automatic QMP balloon controller that expands RAM on demand up to a safe ceiling and returns idle memory back to Linux.
- **Dynamic Thin-Provisioned Storage**: Sparse `qcow2` (default 256 GiB virtual ceiling on fresh installs, NVMe bus) with `discard=unmap,detect-zeroes=unmap`. Live host-size tracking, one-click **Reclaim (TRIM)**, **+64 GB** expansion, and optional auto-grow when C: reaches 90% full. Existing VMs keep their boot controller (`virtio-blk` / `ahci`) automatically.
- **Shared Dynamic GPU (Zero Passthrough Lock)**: Powered by the Apache-2.0 **`accel-virt`** runtime (from `acceleration3/linux-subsystem-windows`). Windows 11 24H2+ gets a real WDDM 3.2 GPU (D3D9/D3D11/D3D12 via DXVK & vkd3d-proton, Vulkan 1.3, OpenGL 4.6, OpenCL 3.0) while Linux keeps full control of your NVIDIA/AMD/Intel GPU simultaneously.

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

## Enabling Shared Dynamic GPU + Dynamic RAM Inside Windows

1. Launch **WinBoat** and make sure **Shared GPU Runtime** is installed (from **Home** or **Configuration**).
2. WinBoat automatically builds and attaches `winboat-drivers.iso` (containing `accel-virt`'s `avgpu.sys` + Vulkan loaders + fast-shutdown `balloon.sys`).
3. Start your VM (safe mode keeps standard VGA active alongside the shared GPU so you never hit a black screen).
4. Inside Windows (via **Desktop** or **VNC**), open the **WinBoat Drivers CD** and double-click **`install-drivers.bat`**.
5. Reboot Windows when prompted.
6. In WinBoat -> **Configuration** -> **Shared Dynamic GPU**, turn ON **Shared GPU Display Active (Driver Installed)**, save, and restart the VM.

> **Note:** `accel-virt` uses Windows test signing (`testsigning on`), so WinBoat automatically uses non-Secure-Boot OVMF (`OVMF_CODE.4m.fd`) when Shared GPU mode is enabled.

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
