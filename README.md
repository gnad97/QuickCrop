# QuickCrop

Chụp một vùng màn hình, đánh dấu chi tiết rồi nhấn **Enter** để sao chép ảnh. Bạn cũng có thể lấy mã màu, đo khoảng cách hoặc chép chữ từ ảnh ngay trong QuickCrop.

[Hướng dẫn sử dụng](docs/guide.md) · [Phím tắt](docs/shortcuts.md) · [Các phiên bản](https://github.com/gnad97/QuickCrop/releases) · [English guide](docs/guide-en.md)

## Chọn bản cho máy của bạn

| Hệ điều hành | Cách mở |
| --- | --- |
| macOS 14 trở lên | Giải nén, kéo QuickCrop.app vào Applications rồi mở ứng dụng. |
| Windows | Mở **QuickCrop-windows.exe**. Bộ cài tự chọn bản phù hợp và thêm QuickCrop vào Start. |
| Linux (glibc 2.35 trở lên, gồm Ubuntu 22.04) | Giải nén rồi chạy **Install QuickCrop**. Ứng dụng tự chọn bản phù hợp và xuất hiện trong menu ứng dụng. |

Trên Wayland, desktop quản lý quyền chụp và phím tắt. Nếu thiếu biểu tượng khay hệ thống hoặc phím tắt, mở QuickCrop rồi bấm **Mở** bên cạnh thao tác trong **Chung**.

Khi Linux thiếu Tesseract, chọn **Chung → Cài OCR** và xác nhận nếu hệ thống yêu cầu. Tính năng này dùng PackageKit.

## Cập nhật

Bấm **Giới thiệu → Kiểm tra và cập nhật** hoặc **Auto Update** trong menu QuickCrop. Nếu có bản mới, ứng dụng xác minh gói, cài và mở lại sau khi bạn hoàn tất thao tác đang làm. QuickCrop chỉ kiểm tra khi bạn bấm nút.

## Bắt đầu

Mở QuickCrop rồi bấm biểu tượng trên thanh menu macOS hoặc khay hệ thống Windows và Linux.

Trên Windows, **PrtSc** chụp một vùng, **Shift+PrtSc** chụp toàn màn hình và **Ctrl+PrtSc** chép chữ. Khi chạy, QuickCrop ưu tiên nhận các tổ hợp PrtSc đã gán, kể cả khi Windows bật Snipping Tool. Thoát QuickCrop hoặc bỏ gán phím để trả phím cho Windows. Nếu ứng dụng khác cũng chặn phím và khởi động sau QuickCrop, hãy tắt phím đó trong ứng dụng kia.

| Chọn trong menu | Cách dùng |
| --- | --- |
| **Chụp một vùng** | Kéo để chọn vùng. Kéo bên trong để di chuyển hoặc kéo cạnh để đổi kích thước. |
| **Chụp toàn màn hình** | Mở cả màn hình trong trình sửa ảnh. Nhấn Enter để sao chép. |
| **Chép chữ từ màn hình (OCR)** | Kéo quanh đoạn chữ rồi dán vào nơi bạn cần. |
| **Sửa ảnh từ clipboard** | Sao chép một ảnh trước, sau đó chọn mục này để cắt hoặc chú thích. |
| **Mở thư mục lưu ảnh** | Xem các ảnh đã lưu. Mặc định là Desktop. |

Trên macOS, lần đầu chụp hãy kéo hàng **QuickCrop** vào danh sách quyền ghi màn hình rồi bật công tắc. Nếu đã thấy QuickCrop trong danh sách, chỉ cần bật công tắc và mở lại app khi macOS yêu cầu.

## Chỉnh sửa nhanh

- **Chú thích** bằng mũi tên, khung, số thứ tự, chữ hoặc bút đánh dấu.
- **Đo khoảng cách** bằng phím **M**, sau đó rê chuột vào khoảng trống. Bấm để ghim số đo.
- **Lấy màu** bằng cách rê chuột trong vùng đã chọn rồi nhấn **Tab**. QuickCrop đóng vùng chụp và chỉ sao chép mã HEX.
- **Lưu ảnh PNG** bằng **⌘S** trên Mac hoặc **Ctrl+S** trên Windows và Linux.

## Cài đặt

Trong **Chung**, bạn có thể đổi ngôn ngữ, phím tắt và thư mục lưu ảnh, bật mở cùng máy hoặc ẩn biểu tượng. Mở QuickCrop lần nữa để hiện lại biểu tượng.

Trong **Giới thiệu**, chọn [Gửi phản hồi](https://github.com/gnad97/QuickCrop/issues/new?template=feedback.md) để góp ý hoặc [Báo lỗi](https://github.com/gnad97/QuickCrop/issues/new?template=bug.md) để mô tả sự cố. GitHub yêu cầu đăng nhập để gửi.

Phát triển bởi [gnad97](https://github.com/gnad97) · [Người đóng góp](https://github.com/gnad97/QuickCrop/graphs/contributors) · [Tài liệu phát triển](docs/development.md)
