# QuickCrop

App chụp màn hình nhanh, nhẹ, viết bằng Rust. Hiện chạy trên macOS 14+; Windows và Linux sẽ được thêm sau `src/platform/`.

## Dùng

| Phím | Việc |
|---|---|
| ⇧⌘2 | Chụp: kéo để chọn vùng; Enter để lấy cả màn hình |
| ⇧⌘1 | OCR: chọn vùng, chữ được chép thẳng vào clipboard |
| Menu → Sửa ảnh từ clipboard | Mở ảnh (hoặc file ảnh) vừa sao chép để vẽ, cắt, OCR; phím tắt đặt trong Cài đặt |
| V | Di chuyển vùng chọn hoặc chú thích |
| R, O | Hình chữ nhật, hình elip |
| L, ⇧L | Đường thẳng, mũi tên (A cũng vẽ mũi tên) |
| B, H | Bút vẽ (P cũng dùng được), bút đánh dấu |
| T | Bấm để gõ tự do hoặc kéo tạo khung tự xuống dòng. Kéo tay nắm trái hoặc phải để đổi chiều rộng, kể cả khi đang gõ. Enter ngắt dòng. Sau khi gõ xong, kéo góc dưới bên phải để đổi cỡ chữ. |
| N | Đánh số |
| ⇧B | Làm mờ vùng kéo chọn |
| M hoặc biểu tượng thước | Rê chuột vào khoảng trống để đo ngang × dọc theo pixel ảnh gốc. Bấm để ghim hoặc bỏ ghim. M hoặc Esc để thoát thước. |
| Tab | Rê chuột trong vùng đã chọn để xem mã HEX cạnh kích thước vùng. Nhấn Tab để đóng vùng chụp và chỉ chép mã `#RRGGBB` của pixel ảnh gốc vào clipboard. |
| C | Nhận dạng chữ trong vùng đang chọn |
| ⌘C / Enter, ⌘S | Sao chép, lưu (mặc định ra Desktop) |
| ⌘Z, ⇧⌘Z, Delete | Hoàn tác, làm lại, xoá chú thích đang chọn |
| Bấm vào chú thích | Chọn lại: kéo tay nắm để đổi hình hoặc cỡ, kéo thân để di chuyển, bấm đúp vào chữ để sửa |
| `[` `]`, lăn chuột, nút −/+ | Giảm, tăng cỡ số, chữ và nét vẽ |
| Shift khi kéo | Hình vuông/tròn, đường theo góc 45° |
| Esc | Chưa chọn vùng: huỷ. Đang gõ chữ: kết thúc gõ. Đã chọn vùng thì sao chép ảnh rồi đóng |
| Nút ✕ | Đóng, không sao chép |

Thước dò màu theo bốn hướng đến cạnh gần nhất hoặc biên vùng chọn. Nền phẳng cho số đo rõ nhất.
Đường đo chỉ hiện trong trình sửa ảnh, không đi vào ảnh lưu hay sao chép.

Khi sửa ảnh từ clipboard, QuickCrop nhận file hoặc dữ liệu ảnh tối đa 128 MiB,
tối đa 67.108.864 pixel và mỗi chiều phải nằm trong giới hạn texture của GPU.
Nếu chép nhiều lần liên tiếp, kết quả OCR cũ sẽ không ghi đè lần chép mới hơn trong QuickCrop.

## Cài đặt

Mở **Cài đặt…** từ biểu tượng trên thanh menu để đổi phím tắt, ngôn ngữ (Tiếng Việt, English), nơi lưu ảnh
và bật mở cùng máy. App không tạo thư mục hay file cấu hình riêng: cài đặt nằm trong preferences của macOS
(`defaults read app.quickcrop.QuickCrop`).

## Build

```sh
./scripts/bundle-macos.sh      # tạo dist/QuickCrop.app
cargo build --profile quick    # build nhanh khi phát triển
cargo test
```

Bản đóng gói sử dụng profile `compact` với LTO toàn bộ, tối ưu kích thước các thư viện
và giữ mức tối ưu tốc độ 3 cho mã QuickCrop. Trên macOS, wgpu dùng Metal.
Các nền tảng khác giữ cấu hình mặc định của egui-wgpu và egui-winit.

Lần chạy đầu cần cấp quyền **Ghi màn hình** rồi mở lại app. Script ký app bằng chứng chỉ
tự tạo `QuickCrop` trong Keychain nếu có, nhờ vậy quyền được giữ qua các bản build. Không có chứng chỉ này thì app
được ký ad hoc và macOS sẽ hỏi lại quyền sau mỗi lần build. Dùng chứng chỉ khác bằng `QUICKCROP_SIGN_IDENTITY`.

## OCR

Dùng Vision của macOS, chạy hoàn toàn trên máy. Sau mỗi bản build mới, macOS cần vài phút để chuẩn bị model;
app tự làm việc này ở nền khi mở lần đầu. Tiếng Hy Lạp và Do Thái chưa được Vision hỗ trợ.

## Công cụ phát triển

Bản `.app` bỏ các lệnh demo và benchmark. Khi phát triển, Cargo bật tính năng
`tools` theo mặc định. Chạy `cargo run --profile compact -- --bench-pipeline` để đo
với cùng cấu hình tối ưu như bản đóng gói.

```sh
quickcrop --bench 3               # chụp 3 lần, in độ trễ
quickcrop --bench-pipeline        # đo riêng thời gian chụp, gửi lệnh GPU và xuất ảnh
quickcrop --demo anh.png thu-muc  # vẽ giao diện và ảnh xuất từ một PNG
quickcrop --settings              # mở luôn cửa sổ Cài đặt
quickcrop --ocr anh.png           # OCR một file
quickcrop --ocr-languages         # các ngôn ngữ máy này hỗ trợ
```

`--bench-pipeline` chạy 6 lần trên màn hình chính, giữ ảnh trong bộ nhớ và không ghi clipboard.
Lần đầu bao gồm khởi động. Thời gian xuất bao gồm gửi lệnh GPU, chờ kết quả và đổi sang RGBA,
chưa tính mã hóa PNG. Nếu chưa có quyền Ghi màn hình, lệnh chỉ đo xuất ảnh với dữ liệu 4K tổng hợp.
