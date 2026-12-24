# Prism

Prism là trình soạn thảo LaTeX cho macOS trên Apple Silicon, dựa trên Lumen ở commit `4f69a8a`. Giao diện dùng GPUI. Logic ứng dụng, vòng lặp trợ lý, công cụ và bộ đọc tài liệu đều viết bằng Rust. Prism dùng MuPDF để hiển thị PDF, Tectonic để biên dịch, tex-fmt để định dạng và SQLite để lưu dữ liệu cục bộ. Bản cài chạy độc lập, không cần Python, Electron, Node.js hay trình duyệt nhúng.

## Mở ứng dụng

Mở `dist/Prism.app` hoặc giải nén `dist/Prism-macOS-arm64.zip` và mở `Prism.app`. Bản mặc định được ký ad hoc để chạy trên máy phát triển. Bản này chưa được Apple công chứng. Lệnh sau kiểm tra hai tệp nén và chạy thử các thành phần trong ứng dụng.

```sh
(cd dist && shasum -a 256 -c Prism-macOS-arm64.zip.sha256 Prism-source.zip.sha256)
scripts/test-bundle.sh dist/Prism.app
open dist/Prism.app
```

- Dùng **New Project** để chọn dự án trắng hoặc một trong các mẫu có sẵn. **Open Folder** mở dự án tại chỗ. Bạn cũng có thể mở thư mục hoặc tệp TeX và BibTeX qua Finder. Project Picker vừa khít nội dung khi chưa có dự án gần đây. Các dự án gần đây nằm trong danh sách cuộn và có thể xóa khỏi danh sách bằng nút ×.
- Bấm **Settings**, chọn **Prism → Settings…** hoặc nhấn **⌘,** để mở cửa sổ cài đặt riêng. Có thể tiếp tục chỉnh sửa tài liệu trong khi cửa sổ này mở. Mở lại sẽ đưa Settings lên trước. Dùng nút đóng của macOS hoặc **⌘W** để đóng riêng cửa sổ cài đặt.
- Prism tự lưu và có thể biên dịch trong khi soạn thảo. Chọn **Recompile** để chạy lại, bấm lần nữa để hủy. Khi biên dịch lỗi, bản PDF thành công gần nhất vẫn hiển thị. Xem lỗi ở **Tools → Log**.
- Trong **Settings → Editor**, chọn **Light**, **Dark** hoặc **System**. Nền **Tools → Project Info**, **Version** và **Log** đi theo giao diện. Ở chế độ tối, trang PDF vẫn trắng theo mặc định. Bật **Settings → PDF Viewer → PDF Dark Mode** để đảo màu trang.
- Nút **History** trên thanh PDF mở danh sách phiên bản mà vẫn giữ trang đang xem. Bấm một phiên bản để so sánh, bấm chuột phải để gắn nhãn, sao chép mã phiên bản hoặc khôi phục.
- Bấm nhãn phiên bản trên màn hình mở dự án để kiểm tra bộ TeX, kết xuất PDF, đọc tài liệu và công cụ trợ lý. Nhãn **Up to date** chỉ đối chiếu các phiên bản cục bộ với bản dựng. Chưa cấu hình máy chủ cập nhật trực tuyến.

## Trợ lý

Mở **Settings → Integrations** và chọn cách kết nối trước khi gửi tin nhắn.

### Dùng gói ChatGPT

Chọn **Continue with ChatGPT**, hoàn tất đăng nhập trong trình duyệt và cho phép dùng gói ChatGPT nếu tài khoản đủ điều kiện. Chọn mô hình trong danh sách mà tài khoản cung cấp. Khi đang dùng API, chọn **Use ChatGPT plan** để chuyển. Nếu gói không dùng được, Prism dừng yêu cầu và hiển thị lỗi. Chuyển sang API luôn cần thao tác riêng của bạn.

**Sign out** ngắt kết nối trong Prism ngay cả khi bản đăng ký cũ bị lỗi hoặc macOS không cho đọc Keychain. Nếu Prism báo chưa xác nhận được việc thu hồi, hãy kiểm tra quyền đã cấp cho Prism trong cài đặt ChatGPT. Có thể dùng lại **Continue with ChatGPT** để cấp quyền cho bản dựng đang mở. Xem thêm [đăng nhập](https://developers.openai.com/siwc/token-sharing-open-source/sign-in) và [giới hạn hỗ trợ](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations).

### Dùng API tương thích OpenAI

1. Chọn **Responses** hoặc **Chat Completions** theo giao thức máy chủ hỗ trợ.
2. Nhập **Base URL**, ví dụ `https://api.openai.com/v1`, và khóa API. Prism yêu cầu HTTPS, cho phép HTTP với máy chủ cục bộ. Có thể bỏ trống khóa nếu máy chủ riêng cho phép.
3. Nhập tên mô hình hoặc bấm **Fetch models** rồi chọn từ danh sách. Bấm **Save and use API** để lưu và chuyển sang API. Yêu cầu qua API có thể phát sinh chi phí riêng.

Prism lưu khóa theo địa chỉ máy chủ trong Keychain. Ô trống giữ nguyên khóa đã lưu cho địa chỉ đó. Biến môi trường `OPENAI_API_KEY` chỉ được xét với địa chỉ OpenAI mặc định trong chế độ API. Khóa và token không nằm trong SQLite. Khi macOS từ chối ghi Keychain, Prism báo rõ thông tin mới chỉ được dùng trong phiên hiện tại. Sau khi thoát ứng dụng, cần đăng nhập hoặc nhập khóa lại. Không cần xóa toàn bộ Keychain.

### Đọc tài liệu

Chọn tệp bằng `@` hoặc đính kèm từ Finder. Trợ lý dùng `Read` trực tiếp. Bạn có thể yêu cầu “Đọc trang 3 đến 5 của bài báo và đối chiếu với bảng trong `data.xlsx`”. Chọn mô hình **hỗ trợ ảnh** để đọc PDF và ảnh. Nhà cung cấp mô hình nhận nội dung được gửi, bao gồm ảnh từng trang. Số trang có thể ảnh hưởng đến chi phí và giới hạn ngữ cảnh.

- [AnyDoc](https://github.com/firecrawl/anydoc) chuyển Word (`doc`, `docx`, `docm`), PowerPoint (`ppt`, `pps`, `pot`, `pptx`, `pptm`, `ppsx`, `ppsm`), Excel (`xls`, `xlsx`, `xlsm`, `xlsb`), OpenDocument (`odt`, `ods`, `odp`), RTF, EPUB và CSV sang Markdown ngay trên máy. Các tài liệu nhị phân mở ở chế độ chỉ đọc. CSV vẫn sửa được dưới dạng văn bản gốc.
- [PDF Inspector](https://github.com/firecrawl/pdf-inspector) nhận diện PDF chữ, bản scan, PDF ảnh và PDF hỗn hợp. MuPDF kết xuất từng trang được yêu cầu. Mô hình nhận một ảnh cho mỗi trang và phần chữ trích được khi đáng tin cậy. Prism không gọi dịch vụ OCR riêng.
- Với PDF tối đa 10 trang, `Read` mặc định lấy toàn bộ. Với tài liệu dài hơn, lượt đầu chỉ trả thông tin tệp nếu chưa chọn trang. Dùng `Read(file_path="paper.pdf", pages="3-5")` hoặc `pages="7"`. Trang bắt đầu từ 1, mỗi lần tối đa 20 trang liên tiếp. Nếu tổng ảnh mã hóa vượt 24 MiB, hãy chia nhỏ khoảng trang.
- `Read` hỗ trợ tệp tối đa 64 MiB, kể cả PNG, JPEG, GIF, WebP, BMP và TIFF. Văn bản và Markdown có số dòng, mặc định 2.000 dòng, tối đa 4.000 dòng và khoảng 96 KiB mỗi lần. Dùng `offset` và `limit` để chọn đoạn. Với CSV, hai tham số này cho phép đọc nguyên văn trước khi sửa.
- Với tệp dài đính kèm ngoài dự án, trợ lý nhận một tên tham chiếu chỉ dùng được cho tệp đó trong phiên hiện tại. Sau khi mở lại lịch sử hoặc thay đổi tệp gốc, hãy đính kèm lại. Ảnh trang PDF được kết xuất cho lượt đọc không ghi vào SQLite. Nội dung văn bản, hình ảnh đính kèm trực tiếp và tóm tắt công cụ có thể nằm trong lịch sử trò chuyện.

### Sửa và kiểm tra LaTeX

- `Glob` tìm tệp, `Grep` tìm nội dung nguồn và `Read` đọc đoạn cần chỉnh. `Write` tạo tệp văn bản hoặc ghi lại toàn bộ. Trước khi sửa tệp đã có, trợ lý cần đọc phiên bản hiện tại trong cuộc trò chuyện. Nếu tệp thay đổi bên ngoài hoặc kết quả đọc bị cắt tự động, trợ lý phải đọc lại đoạn cần sửa.
- `Edit` dùng `file_path`, `old_string`, `new_string` và `replace_all` theo [cách thay chuỗi của Claude Code](https://code.claude.com/docs/en/tools-reference#edit-tool-behavior). Chuỗi cũ phải khớp đúng cả khoảng trắng và thụt dòng. Mặc định cần một vị trí duy nhất. Dùng `replace_all=true` để thay mọi lần xuất hiện của cùng một chuỗi trong tệp. Với các thay đổi khác nhau, gọi `Edit` riêng cho từng thay đổi. Chuỗi mới rỗng chỉ xóa đoạn khớp.
- `Compile` và `ReadCompileErrors` dùng chung Tectonic và dữ liệu **Tools → Log** với trình soạn thảo. Sau một nhóm thay đổi LaTeX, BibTeX, tệp kiểu hoặc dữ liệu bảng, Prism tự biên dịch khi lệnh cho phép. Trợ lý được hướng dẫn chỉ sửa lỗi thuộc yêu cầu hoặc do thay đổi vừa thực hiện. Prism dừng sau tối đa ba lần sửa không thành công hoặc sớm hơn nếu lỗi lặp lại.
- Khi bạn yêu cầu xuất, `ExportPDF` dùng bản biên dịch thành công còn khớp với nguồn hoặc biên dịch lại. Trợ lý chọn đường dẫn `.pdf` tương đối trong dự án, ví dụ `exports/luan-van.pdf`. Nếu tệp đích đã tồn tại, chọn **Overwrite** để ghi đè hoặc **Cancel** để giữ nguyên. Bản xem trước thành công gần nhất vẫn hiển thị khi lần biên dịch mới lỗi.
- `AskUserQuestion` cho phép bạn chọn phương án hoặc nhập câu trả lời. `Bash` dùng cho các tác vụ khác và cần xác nhận mỗi lần chạy.

### Sử dụng và dữ liệu

- Nhập `@` để nhắc đến tệp, `/` để chọn lệnh. Prism đọc lệnh Markdown từ `.prism/commands` trong dự án và `~/.prism/commands`. Lệnh `/init` hỗ trợ soạn hướng dẫn `AGENTS.md`.
- Khi gửi tin nhắn, nhà cung cấp đã chọn nhận lịch sử hội thoại, nội dung đính kèm, ngữ cảnh dự án và kết quả những công cụ được gọi. Kiểm tra dữ liệu nhạy cảm trước khi gửi. Trợ lý có thể đọc tệp dự án, tìm kiếm và đề xuất chỉnh sửa. Kiểm tra thay đổi bằng **Keep All**, **Undo All** hoặc từng đoạn. Thay đổi đã áp dụng có thể có trên đĩa trước khi bạn duyệt.
- Mỗi lệnh Bash cần chọn **Run once**. Lệnh chạy với cấu hình chỉ đọc của `sandbox-exec` trên macOS. Nếu máy không có công cụ này, lệnh sẽ thất bại.
- Trong **Integrations → Zotero**, dùng khóa Zotero hoặc OAuth. OAuth yêu cầu cấu hình riêng `ZOTERO_CONSUMER_KEY` và `ZOTERO_CONSUMER_SECRET`. Chọn **Collections** để đồng bộ BibTeX. Nếu mục đã sửa cục bộ xung đột với thư viện, Prism dừng để tránh ghi đè.

## Phím tắt

| Phím | Thao tác |
| --- | --- |
| ⌘S | Lưu |
| ⌘↩ hoặc ⌘⇧M | Biên dịch |
| ⌘⇧I | Định dạng khi bật tùy chọn định dạng |
| ⌘P hoặc ⌘K | Tìm tệp |
| ⌘F hoặc ⌘⌥F | Tìm trong tài liệu hoặc tìm và thay thế |
| ⌘B, ⌘I, ⌘/ | In đậm, in nghiêng, bật tắt chú thích |
| ⌘X | Chụp vùng PDF để hỏi trợ lý |
| ⌘+, ⌘−, ⌘0 | Phóng to, thu nhỏ, đặt lại theo vùng đang chọn |
| ⌘Y, ⌘N | Giữ hoặc hoàn tác tất cả thay đổi đang chờ duyệt |
| ⌘, | Mở hoặc đưa cửa sổ Settings lên trước |
| ⌘⇧N, ⌘W, ⌘Q | Cửa sổ mới, đóng cửa sổ, thoát |

## Dữ liệu trên máy

Prism có hồ sơ riêng trong `~/Library/Application Support/Prism`, gồm `prism.sqlite3` và các bản phục hồi khi có xung đột. Không tự nhập hồ sơ Lumen. Bộ nhớ đệm TeX của ứng dụng nằm ở `~/Library/Caches/com.logitropic.prism`. Mỗi dự án có lịch sử riêng ở `.prism/history.git`. Thư mục này có thể chứa cả nội dung đã xóa khỏi tài liệu. Kiểm tra trước khi chia sẻ dự án. Prism không tạo commit trong kho Git của bạn.

Các tài nguyên để biên dịch sáu mẫu có sẵn trong bản cài. Khi tài liệu cần gói TeX chưa lưu, Tectonic có thể cần mạng. Dữ liệu mở rộng được lưu bên ngoài ứng dụng.

## Phát triển

Cần macOS Apple Silicon, Rust stable với Cargo, rustfmt và Clippy, Xcode với bộ công cụ Metal, cùng `uv`. Bản dựng đã được kiểm tra với Rust 1.100.1 và uv 0.13.13. Lần đầu cần mạng để tải các phụ thuộc.

```sh
scripts/prism bootstrap
scripts/prism check --locked
scripts/prism run --locked
```

Dùng `scripts/prism` để áp dụng bản vá GPUI trong `.work/gpui-src` và quản lý dung lượng. Bản vá hỗ trợ thu phóng, vị trí con trỏ, IME và hiển thị văn bản. Script đối chiếu mã kiểm tra gói gốc với `Cargo.lock`. Cargo registry và mã nguồn Lumen giữ nguyên.

```sh
scripts/prism fmt --all -- --check
scripts/prism clippy --locked --all-targets --features visual-tests -- -D warnings
scripts/prism verify
scripts/prism package --test
scripts/prism package
```

- `verify` chạy kiểm thử Rust, vòng lặp trợ lý với phản hồi HTTP giả lập, chính sách dọn đĩa và thao tác GPUI với dự án tạm, Keychain giả lập và máy chủ loopback. Kiểm thử GUI cần phiên đăng nhập đồ họa của macOS. Các kiểm thử này không xác minh đăng nhập thật vào dịch vụ bên ngoài.
- `package --test` tạo ứng dụng tạm, kiểm tra ngoại tuyến, chạy lại các thao tác giao diện rồi xóa bản thử. `package` tạo ứng dụng phát hành, ZIP ứng dụng, ZIP mã nguồn và hai tệp SHA-256 trong `dist`. Bản ZIP ứng dụng được giải nén và kiểm tra lại trước khi thay thế bản trước.
- Có thể đặt `PRISM_CODESIGN_IDENTITY` khi đóng gói bản phát hành nếu bạn có chứng thư ký mã phù hợp. Script không gửi bản dựng cho Apple.
- Mã nguồn giao diện ở `src/picker.rs` và `src/workspace/`. Luồng trợ lý ở `src/agent.rs`, `src/agent/` và `src/auth.rs`. Bộ đọc ở `src/reader.rs`, thông tin biên dịch ở `src/compiler/report.rs`. Vòng lặp tham khảo [mã Codex](https://github.com/openai/codex/blob/c38deaad741577294d6fc4769532ec6c3d07dc79/codex-rs/core/src/session/turn.rs). Prism tự quản lý lịch sử, sự kiện streaming, điều phối công cụ và hủy lượt chạy.
- Python chỉ dùng khi phát triển để chuẩn bị CMake, mô phỏng máy chủ kiểm thử, kiểm tra giao diện, tạo danh mục giấy phép và đóng gói mã nguồn. Bộ mẫu kiểm thử chuyển đổi tài liệu có [nguồn và giấy phép riêng](tests/documents/README.md).

### Dung lượng

`scripts/prism` kiểm tra dung lượng trước và sau mỗi lệnh. Khi tổng `target` và `.work` vượt 10 GiB hoặc đĩa còn dưới 20 GiB, script ưu tiên dọn tệp tạm và dữ liệu có thể tạo lại. Mục tiêu là đưa dữ liệu bản dựng về 6 GiB nếu có thể và giữ ít nhất 20 GiB trống. Dưới 10 GiB trống sau khi dọn, lệnh dựng mới sẽ dừng. Script bỏ qua thư mục chứa chương trình đang chạy và hoãn dọn trong lúc biên dịch.

```sh
scripts/disk-maintenance.sh status
scripts/disk-maintenance.sh dry-run
scripts/disk-maintenance.sh auto
```

Tham số `clean` dọn toàn bộ phần có thể tạo lại trong phạm vi danh sách của script. Không dọn `dist`, mã nguồn, dữ liệu người dùng, dự án khác, bộ công cụ hoặc cache chung của hệ thống.

## Giấy phép và nguồn tài nguyên

Mã Prism sử dụng AGPL-3.0-only, xem [LICENSE](LICENSE). Giao diện, mẫu và tài liệu mẫu dựa trên dự án Lumen của Logitropic. Project Picker dùng wordmark từ [logitropic.svg](https://github.com/logitropic/assets/blob/db29304328598e902b6d0174f1c237d1ac4b5909/logitropic.svg). Biểu tượng ứng dụng được tạo từ phần biểu tượng trong cùng tệp bằng [scripts/build-icon.sh](scripts/build-icon.sh). Thông tin về Geist, Inter, Lucide, Tectonic và tex-fmt có trong [licenses](licenses). Bản ứng dụng có thêm thông tin phụ thuộc trong `Contents/Resources/licenses`. Trước khi phân phối ra ngoài, hãy xác nhận quyền phân phối logo, mẫu, phông chữ và những tài nguyên TeX đi kèm.
