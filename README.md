# QuickCrop

App chụp màn hình nhanh, nhẹ, viết bằng Rust. Hiện chạy trên macOS 14+; Windows và Linux sẽ được thêm sau `src/platform/`.

## Dùng

| Phím | Việc |
|---|---|
| ⇧⌘2 | Chụp: kéo để chọn vùng; Enter để lấy cả màn hình |
| ⇧⌘1 | OCR: chọn vùng, chữ được chép thẳng vào clipboard |
| Menu → Sửa ảnh từ clipboard | Mở ảnh (hoặc file ảnh) vừa sao chép để vẽ, cắt, OCR; phím tắt đặt trong Cài đặt |
| V R O A L P H T N B | Di chuyển, khung, elip, mũi tên, đường thẳng, bút, tô sáng, chữ, đánh số, che mờ |
| C | Nhận dạng chữ trong vùng đang chọn |
| ⌘C / Enter, ⌘S | Sao chép, lưu (mặc định ra Desktop) |
| ⌘Z, ⇧⌘Z, Delete | Hoàn tác, làm lại, xoá chú thích đang chọn |
| Bấm vào chú thích | Chọn lại: kéo tay nắm để đổi hình hoặc cỡ, kéo thân để di chuyển, bấm đúp vào chữ để sửa |
| `[` `]`, lăn chuột, nút −/+ | Giảm, tăng cỡ số, chữ và nét vẽ |
| Shift khi kéo | Hình vuông/tròn, đường theo góc 45° |
| Esc | Chưa chọn vùng: huỷ. Đang gõ chữ: kết thúc gõ. Đã chọn vùng: sao chép rồi đóng |
| Nút ✕ | Đóng, không sao chép |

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

Lần chạy đầu cần cấp quyền **Ghi màn hình** rồi mở lại app. Script ký app bằng chứng chỉ
tự tạo `QuickCrop` trong Keychain nếu có, nhờ vậy quyền được giữ qua các bản build. Không có chứng chỉ này thì app
được ký ad hoc và macOS sẽ hỏi lại quyền sau mỗi lần build. Dùng chứng chỉ khác bằng `QUICKCROP_SIGN_IDENTITY`.

## OCR

Dùng Vision của macOS, chạy hoàn toàn trên máy. Sau mỗi bản build mới, macOS cần vài phút để chuẩn bị model;
app tự làm việc này ở nền khi mở lần đầu. Tiếng Hy Lạp và Do Thái chưa được Vision hỗ trợ.

## Công cụ phát triển

```sh
quickcrop --bench 3               # chụp 3 lần, in độ trễ
quickcrop --demo anh.png thu-muc  # vẽ giao diện và ảnh xuất từ một PNG
quickcrop --settings              # mở luôn cửa sổ Cài đặt
quickcrop --ocr anh.png           # OCR một file
quickcrop --ocr-languages         # các ngôn ngữ máy này hỗ trợ
```
