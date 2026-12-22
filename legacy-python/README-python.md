# Mint Task Manager

Ứng dụng Task Manager native dành cho **Linux Mint / Ubuntu / Debian** (Python 3 + GTK3 + Cairo + `psutil`).

## Tính năng đầy đủ

- **Processes:** gom nhóm theo ứng dụng (`.desktop` & cây `ppid`), cột **GPU & VRAM** (NVIDIA `nvidia-smi pmon`), cập nhật in-place, tìm kiếm (`Ctrl+F`), sắp xếp, End Task / Force Kill (`pkexec` fallback), dialog Properties.
- **Performance:** thanh chia kéo chỉnh độ rộng (`Gtk.Paned`), tự cuộn khi thu nhỏ cửa sổ, biểu đồ Cairo bo góc có gradient & thang `100% / 50%`:
  - **CPU:** tổng %, lưới từng logical processor, GHz, load average, uptime, **nhiệt độ CPU** (`coretemp`/`k10temp`).
  - **Memory:** biểu đồ 60s, thanh phân bổ Used / Cached+Buffers / Available, Swap.
  - **Disk:** Active time %, Read/Write speed, Capacity, IOPS (`/proc/diskstats`).
  - **Network:** tự lọc card mạng ảo (`docker*`, `br-*`, `veth*`, `virbr*`), biểu đồ Download/Upload riêng, IPv4, link speed, tổng dung lượng.
  - **Multi-GPU:** tự nhận diện tên gọn (**Intel `i915`**, **AMD `amdgpu`**, **NVIDIA `nvidia-smi`**), thanh **VRAM bar**, nhiệt độ, công suất, xung nhịp.
- **Startup:** bật/tắt an toàn các app khởi động (`~/.config/autostart` override).
- **Services:** quản lý `systemd` services (System/User), lọc trạng thái, Start/Stop/Restart, xem 30 dòng `journalctl`.
- **Details:** bảng phẳng đầy đủ (PID, PPID, User, Nice, CPU, RSS, VMS, Threads, GPU, Command Line), chế độ **Tree View** (cây tiến trình), `Copy Cmd`, `Pause`/`Resume`, `Renice…`, `End Task`.
- **Status bar:** hiển thị live CPU % + nhiệt độ, Memory %, GPU %, **Pin laptop** (nếu có), tổng process và uptime.

## Cài đặt & Chạy

```bash
# Chạy trực tiếp
python3 run.py

# Cài shortcut vào Menu ứng dụng (kiểm tra sẵn dependency)
chmod +x install.sh && ./install.sh

# Gỡ shortcut
./install.sh --uninstall
```

> **Gợi ý phím tắt giống Windows:** mở *System Settings → Keyboard → Shortcuts → Custom Shortcuts* và gán `Ctrl+Shift+Esc` trỏ tới:
> `python3 "/home/jim/AI_WORK/Task Manager/run.py"`

## Chạy unit test

```bash
python3 -m unittest discover -s tests -v
```
