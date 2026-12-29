# Phát triển QuickCrop

## Dùng bản thử Windows và Linux

Trên Windows, mở tệp `.exe` trực tiếp. Nếu cần OCR, cài tính năng nhận dạng ký tự cho ngôn ngữ muốn dùng trong cài đặt ngôn ngữ của Windows.

Trên Linux, giải nén gói rồi chạy `./$(uname -m)/quickcrop`. Máy cần driver Vulkan của GPU, X11 và phông chữ hệ thống.
Ví dụ cài các thư viện và công cụ phụ trợ trên Debian hoặc Ubuntu bằng lệnh sau.

```sh
sudo apt install libvulkan1 mesa-vulkan-drivers libx11-xcb1 libxkbcommon-x11-0 libxrandr2 libxcursor1 libxi6 libxinerama1 libxfixes3 fonts-dejavu-core xdg-utils zenity tesseract-ocr tesseract-ocr-eng tesseract-ocr-vie
```

Zenity hoặc KDialog dùng cho hộp chọn thư mục. Tesseract chỉ cần cho OCR. QuickCrop ưu tiên các gói `eng` và `vie` nếu có.

## Build

```sh
./scripts/bundle-macos.sh      # tạo dist/QuickCrop.app
cargo build --locked --profile compact --no-default-features  # Windows, Linux
cargo build --profile quick    # build nhanh khi phát triển
cargo test
```

Bản đóng gói sử dụng profile `compact` với LTO toàn bộ, tối ưu kích thước các thư viện
và giữ mức tối ưu tốc độ 3 cho mã QuickCrop. Trên macOS, wgpu dùng Metal.
Windows tạo `target/compact/quickcrop.exe`, Linux tạo `target/compact/quickcrop`.

Trên macOS, chọn **Cài đặt → Cấp quyền…** hoặc bấm phím chụp khi chưa cấp quyền. QuickCrop mở mục **Ghi màn hình** trong Cài đặt hệ thống. Kéo thẻ QuickCrop từ cạnh dưới màn hình vào danh sách rồi bật công tắc. Nếu ứng dụng đã có trong danh sách, chỉ cần bật công tắc. Bạn cũng có thể bấm **+** và chọn `QuickCrop.app`. Mở lại ứng dụng nếu macOS yêu cầu.

Script ký app bằng chứng chỉ
tự tạo `QuickCrop` trong Keychain nếu có, nhờ vậy quyền được giữ qua các bản build. Không có chứng chỉ này thì app
được ký ad hoc và macOS sẽ hỏi lại quyền sau mỗi lần build. Dùng chứng chỉ khác bằng `QUICKCROP_SIGN_IDENTITY`.

## OCR

Các nền tảng đều nhận dạng chữ trên máy. Trên macOS, QuickCrop dùng Vision. Sau mỗi bản build mới, macOS cần vài phút để chuẩn bị model;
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

### Kiểm thử Linux X11

Sau khi build bản compact, chạy `./scripts/test-linux-x11.sh`. Cần Xvfb, xauth, dbus-run-session, xclip và xdotool.
Script tạo màn hình ảo, clipboard và thư mục tạm để kiểm tra phím chụp vùng, Tab lấy mã HEX, Ctrl+C chép ảnh và Ctrl+S lưu PNG.

## Phát hành và tự cập nhật

Nhánh phát hành là `master`. Mỗi lần push lên nhánh này, GitHub Actions chạy kiểm thử và build bản compact cho macOS Universal (Apple Silicon và Intel), Windows x64, Linux X11 x64 và ARM64. CI gộp hai kiến trúc Linux vào một tệp tar.gz rồi ký ba gói, tạo tag và đăng [GitHub Release](https://github.com/gnad97/QuickCrop/releases). Bản đầu là `v0.0.1`. Mỗi lần phát hành tiếp theo tăng số cuối của tag lớn nhất. Tăng `package.version` trong Cargo.toml nếu muốn đặt mốc phiên bản cao hơn. Có thể chạy thủ công **Actions → Desktop release → Run workflow** trên `master`.

- macOS dùng file ZIP. Giải nén và chuyển QuickCrop.app vào thư mục có quyền ghi như `~/Applications`. Bản CI ký ad hoc, chưa notarize bằng Apple Developer ID. macOS có thể yêu cầu cấp lại quyền chụp màn hình sau cập nhật.
- Windows dùng tệp EXE trong thư mục có quyền ghi. Bản thử chưa ký Authenticode.
- Linux dùng `QuickCrop-linux.tar.gz`. Chạy `./x86_64/quickcrop` trên máy x64 hoặc `./aarch64/quickcrop` trên ARM64.

QuickCrop chỉ kiểm tra và cài bản mới khi bạn chọn **Auto Update** trên menu khay hệ thống. Không có lịch kiểm tra khi mở app hoặc theo ngày. Trình cập nhật hiện sử dụng [GitHub CLI](https://cli.github.com/) đã đăng nhập. App không chứa token. Nếu thiếu quyền hoặc đang offline, có thể tiếp tục dùng bản hiện tại.

QuickCrop chỉ cài phiên bản cao hơn có chữ ký Ed25519 hợp lệ cho đúng tag, tên gói và nội dung. Chữ ký nằm trong phần ghi chú ẩn của bản phát hành. Mở lại app để chạy phiên bản vừa cài. Build phát triển không tự cập nhật. Dùng `quickcrop --version` để xem phiên bản. Để kiểm tra gói mới nhất trên máy phát triển mà không cài, chạy `cargo test --locked verify_latest_without_installing -- --ignored`.

Khóa riêng PEM nằm trong GitHub Actions Secret `QUICKCROP_SIGNING_KEY`. Khóa công khai tương ứng nằm trong `packaging/update-key.bin`. Nếu thay khóa mà không có bước chuyển tiếp, các bản đã cài phải được nâng cấp thủ công. Chỉ cho phép người tin cậy sửa workflow và push lên nhánh phát hành.
