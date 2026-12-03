<p align="center">
  <img src="assets/banner.svg" alt="redactly：个人数据留在你的机器上，AI API 只看到占位符" width="820">
</p>

<p align="center">
  一个本地代理：在请求到达云端 AI API 之前遮蔽个人数据，并在回复中把真实值还原回去。
</p>

<p align="center">
  <a href="https://github.com/hytztrk-ux/redactly/actions/workflows/ci.yml"><img src="https://github.com/hytztrk-ux/redactly/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/rust-1.88%2B-orange.svg" alt="Rust 1.88+">
  <img src="https://img.shields.io/badge/platform-Linux%20%7C%20macOS%20%7C%20Windows-lightgrey.svg" alt="Platforms: Linux, macOS, Windows">
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="README.tr.md">Türkçe</a> · <b>简体中文</b>
</p>

> 本文为英文 README 的翻译。如有出入，以[英文版](README.md)为准。

---

你把 OpenAI、Anthropic 或 Gemini SDK 指向 `http://127.0.0.1:8790`，而不是服务商的地址。redactly 会在请求中找出身份证号、IBAN、电话号码、电子邮件地址、银行卡号、税号、IP 地址和 API 密钥，把每一个替换成 `<EMAIL_1>` 这样的占位符，再转发请求，然后把回复中的占位符重新替换成真实值，流式回复也一样。服务商永远收不到这些值；你的应用也永远看不到占位符。它面向那些需要把客户文本发给这些 API、但不能连同客户数据一起发送的开发者和公司。除国际通用格式外，土耳其的格式（T.C. 身份证号、VKN 税号、土耳其 IBAN、土耳其电话号码、Troy 卡组织）也得到完整支持。

检测基于模式匹配并带校验：只有两位校验码都正确时，一个数字才会被当作 T.C. 身份证号；只有长度符合国家规定且通过 mod-97 校验时才算 IBAN；只有发卡行前缀和 Luhn 校验位都正确时才算银行卡号。它不识别姓名或地址；详见[局限](#局限)。

<p align="center">
  <img src="assets/proxy.svg" alt="经过 redactly 代理的请求：客户端拿回真实值，上游收到的是占位符" width="820">
</p>

<p align="center"><sub>经过代理的一次请求。这里的上游是一个本地模拟服务，它回显提示词并记录收到的内容；输出来自发布版二进制文件。</sub></p>

同样的检测也可以不经过代理，直接用于文件。`redactly scan` 报告哪些内容会被遮蔽，只要发现任何内容就以 1 退出，所以可以用来把关 CI 任务或 pre-commit 钩子：

<p align="center">
  <img src="assets/scan.svg" alt="redactly scan 的输出：在一份客服工单中找到的每个值的行号、列号、类型和长度" width="560">
</p>

`redactly mask` 和 `redactly unmask` 借助一个映射文件完成往返转换，适用于你想粘贴到聊天窗口或交给批处理任务的文本：

<p align="center">
  <img src="assets/mask.svg" alt="redactly mask 写入占位符，redactly unmask 还原出逐字节一致的原文" width="720">
</p>

## 快速开始

目前从源码编译是安装方式（需要 Rust 1.88 或更高版本）。Linux、macOS 和 Windows 的预编译二进制文件在 [Releases 页面](https://github.com/hytztrk-ux/redactly/releases)。

```sh
cargo install --git https://github.com/hytztrk-ux/redactly --locked

redactly init      # 生成带注释的 redactly.toml（可选；默认配置即可使用）
redactly check     # 校验配置，并显示已启用的内容
redactly proxy     # 监听 http://127.0.0.1:8790
```

然后只需修改代码中的 base URL。API 密钥会原样透传，所以它们留在原来的地方（环境变量或你的密钥管理工具）：

```python
from openai import OpenAI
client = OpenAI(base_url="http://127.0.0.1:8790/openai/v1")

import anthropic
client = anthropic.Anthropic(base_url="http://127.0.0.1:8790/anthropic")

from google import genai
from google.genai import types
client = genai.Client(http_options=types.HttpOptions(base_url="http://127.0.0.1:8790/gemini"))
```

OpenAI 和 Anthropic 的 SDK 也会读取 `OPENAI_BASE_URL` 和 `ANTHROPIC_BASE_URL`，所以现有程序无需修改代码就能指向代理。任何其他兼容 OpenAI 的服务器，只需配置自己的 `[[route]]` 即可：

```toml
[[route]]
prefix = "/local"
upstream = "http://127.0.0.1:11434"
```

## 功能

- **带校验的检测器：** T.C. 身份证号（两位校验码）、VKN 税号（校验位，默认还要求附近出现“vergi”/“VKN”/“tax”）、79 个国家的 IBAN（登记长度和 mod 97）、银行卡（发卡行前缀和 Luhn，包括 Troy）、土耳其手机和固话号码（运营商和区号前缀）、以 `+` 开头的国际号码、电子邮件（包括 `ayşe@örnek.com.tr` 这类非 ASCII 地址）、IPv4、IPv6，以及常见格式的 API 密钥和令牌（OpenAI、Anthropic、AWS、GitHub、GitLab、Google、Slack、Stripe、Hugging Face、JWT、PEM 私钥）。单词边界支持 Unicode，所以 `ş10000000146` 不算身份证号，而 `(10000000146)` 和 `TC:10000000146.` 算。
- 在配置中定义**你自己的规则和允许列表**：带自定义占位符标签的正则表达式，以及永远不遮蔽的值或模式。每个内置检测器都可以单独关闭。
- **稳定的占位符：** 同一请求中相同的值得到相同的占位符，所以模型仍然能分辨两处提到的是同一个人。请求中已经存在的占位符形式的文本（用户手动输入的 `<EMAIL_1>`）永远不会被复用，所以还原时不会把它变成某个人的地址。
- **流式传输：** 服务器发送事件（SSE）流会逐个事件还原。被两个事件切成两半的占位符（先是 `"<EMA"`，然后是 `"IL_1> ..."`）会被暂扣到完整为止；无需修改的事件逐字节原样透传。
- **JSON 仍然是 JSON：** 只修改字符串值；键、数字（精确位数）和键的顺序都保持不变。把 `<` 转义为 `<` 的回复同样能还原。没有需要遮蔽内容的请求会逐字节原样转发。
- **默认拒绝：** 不是 JSON 或文本的请求体（文件上传、音频）默认以 415 拒绝，而不是未经扫描就发出。无效的 JSON 以 400 拒绝。这两种情况下都不会有任何内容发往上游。
- **审计日志和统计：** 每个请求一行 JSON，记录路由、状态以及每种类型被遮蔽了多少个值，从不记录值本身、占位符、请求头或查询字符串。`GET /_redactly/stats` 显示启动以来的计数；`redactly stats` 汇总日志。
- **认证请求头原样透传**，并且从不记录。
- **文件和标准输入：** `scan`（文本或 JSON 报告）、`mask` 和 `unmask`，映射文件可以由多个文件共用。往返转换逐字节一致，包括换行符和看起来无效的占位符。
- 输出支持英文和土耳其文（`--lang`、配置中的 `language` 或 `LANG`）。

## 工作原理

```mermaid
flowchart LR
    app[你的应用 / SDK] -->|带真实值的请求| mask[redactly：检测 + 遮蔽<br/>每个请求独立的映射]
    mask -->|只有占位符| api[AI API<br/>OpenAI / Anthropic / Gemini]
    api -->|带占位符的回复<br/>JSON 或 SSE 流| restore[redactly：还原]
    restore -->|真实值| app
    mask --> audit[(审计日志<br/>类型和数量)]
```

每个请求都有自己的映射，只在该请求期间保存在内存中，之后即被丢弃。回复中的占位符只有在它是为同一请求创建的情况下才会被替换，所以一个客户端永远不会收到另一个客户端的值，即使模型自己编造了一个占位符。代理不会把映射写入磁盘。

对上游的请求，redactly 会要求不压缩的回复（`accept-encoding: identity`），以便还原占位符。

## 与常见方案对比

| | redactly | 原样发送数据 | 在每个应用内写遮蔽代码 | 托管隐私网关 |
|---|---|---|---|---|
| 在哪里移除数据 | 在你的机器上，请求发出之前 | 完全不移除 | 在你的进程中 | 在网关服务商的服务器上 |
| 需要对应用做的修改 | 只改 base URL | 无 | 每个应用都要写代码 | base URL 加一个账号 |
| 回复中还原真实值 | 是，包括流式回复 | 不适用 | 只有你自己实现才有 | 视情况而定 |
| 姓名、地址、自由文本 | 不检测 | 不适用 | 取决于你的实现 | 通常用机器学习模型检测 |
| 土耳其格式（TCKN、VKN、土耳其电话） | 内置，带校验和验证 | 不适用 | 需要自己写 | 视情况而定 |

如果你需要移除姓名和地址，就需要在 redactly 之外（或代替它）使用基于模型的检测器。redactly 针对的是那些可以用模式可靠识别的结构化标识符，而且识别时不需要把任何内容发给第三方。

## 实测数据

在本版本、编译它的机器上测得（Linux x86_64，2 核，与其他编译任务共用）。这些是实测数据，不是保证。

| | |
|---|---|
| 发布版二进制文件（`target/release/redactly`，已 strip） | 4.0 MiB（4 165 064 字节） |
| 代理启动后空闲时的常驻内存（`VmRSS`） | 6.6 MiB（6 724 kB） |
| 处理 4 100 个请求后的代理常驻内存（峰值） | 7.2 MiB（7 340 kB），3 个线程 |
| 每个 JSON 请求增加的延迟（中位数） | 0.13 ms（经代理 0.26 ms，直连 0.13 ms） |
| `redactly mask` 处理含 35 063 个值的 10 MiB 文本文件 | 0.14 秒，RSS 峰值 28 MiB |
| `redactly scan` 处理同一文件 | 0.12 秒，RSS 峰值 24 MiB |

延迟数据来自同一台机器上一个 Python 客户端向一个 Python 模拟上游发送的 1 000 个顺序 keep-alive 请求；每个请求 689 字节，遮蔽并还原了 20 个值（5 个不同的值）。内存测试是同一基准测试再加上流式回复。文件处理时间取三次运行中的最好成绩；对结果执行 unmask 得到的文件逐字节一致。

## 文档

完整参考见 [docs/reference.md](docs/reference.md)：每个命令和选项、退出码、每个配置项、每个检测器及其接受的格式、请求和回复如何处理、审计日志和映射文件的格式，以及 SDK 设置。带注释的示例配置见 [`redactly.example.toml`](redactly.example.toml)；`redactly init` 生成的也是这个文件。

## 局限

redactly 减少了离开你机器的数据。它不是合规保证（无论是 KVKK、GDPR 还是其他法规），它本身也不会让把客户数据发给第三方变得合法。

- **只基于模式匹配。** 姓名、邮寄地址、出生日期、健康信息以及任何其他自由形式的敏感文本都**不会**被检测。“Ayşe Yılmaz”会原样通过。自定义规则只对有固定模式的内容有帮助。
- **为降低误报而有意留下的检测空缺：** 不带前导 0 也不带空格书写的十位土耳其手机号（`5321234567`）不会被检测；国际号码只有以 `+` 开头时才会被检测；VKN 税号只有在附近出现“vkn”、“vergi”或“tax”时才会被遮蔽，除非你关闭这一要求；`444 1 444` 这样的短号码不会被检测；IPv6 至少需要三组，或者第一组是四位数（`fe80::1` 可以，`::1` 不行）。
- **模型看到的是占位符。** 关于值本身的问题（“这个 IBAN 有效吗？”、“这个区号是哪个城市？”）无法得到回答。如果模型改写了占位符（`<EMAIL 1>`、`<E-MAIL_1>`），就不会被还原。
- **编号按请求计算。** 在长对话中，如果历史记录的顺序发生变化，同一个人可能在一个请求中是 `<EMAIL_1>`，在下一个请求中是 `<EMAIL_2>`。
- **只扫描文本。** JSON 的键不会被遮蔽。`proxy.skip_keys` 中列出的键下的字符串值（模型名称、角色、base64 `data`）以及 data URL 不会被扫描。图片、PDF 和音频永远不会被扫描：非 JSON 的请求体默认被拒绝，如果你设置了 `non_json = "forward"`，则不经扫描直接转发。
- **工具调用参数中的还原值**会原样插入参数字符串中。内置检测器从不匹配引号或反斜杠，所以对它们来说是安全的；匹配 `"` 的自定义规则可能产生无效的参数 JSON。
- **流式传输指的是 SSE。** 其他流式格式（例如不带 `alt=sse` 的 Gemini，它发送的是一个 JSON 数组）会被缓冲，完整后再还原，所以回复会一次性到达。不支持 WebSocket 和实时 API。上游连接使用 HTTP/1.1。
- **压缩的回复不会被还原。** redactly 要求不压缩的回复；如果上游仍然压缩了，占位符就会到达客户端（会记录日志）。
- **TLS 信任：** 上游证书依据内置的 Mozilla 根证书库进行校验。暂不支持使用私有 CA、会检查 TLS 流量的企业代理。
- **只在本地模拟服务上测试过。** 代理已在模拟 OpenAI、Anthropic 和 Gemini 协议格式的本地模拟服务器上测试过，也用指向它的官方 Python SDK（openai 3.60.0、anthropic 2.14.0、google-genai 3.6.1）测试过，但没有在真实的服务商 API 上测试。
- **代理没有访问控制。** 任何能访问该端口的人都可以通过它发送请求。它默认监听 127.0.0.1；请保持这样。
- 审计日志没有轮转。请求体会被完整缓冲（上限为 `max_body_mb`，默认 32 MiB）。

## 路线图

只是想法，不是承诺：

- 可选的按对话映射，每个客户端相互隔离，使编号在多个请求之间保持稳定。
- 可选的本地模型，用于识别姓名和地址。
- 更多国家的格式（其他国家的身份证号和税号、邮政编码）。
- 为会检查 TLS 流量的代理提供自定义 CA 证书包，以及 HTTP/2 上游。
- 审计日志轮转和 Prometheus 端点。
- 为 `redactly scan` 提供现成的 pre-commit 和 CI 配方。

## 参与贡献

欢迎提交 bug 报告和 pull request，可以用英文或土耳其文，也欢迎使用中文。参见 [CONTRIBUTING.md](CONTRIBUTING.md)。如果 redactly 漏掉了某个值，或者遮蔽了不该遮蔽的内容，最有用的是发送一段最小的示例文本（使用编造的值）。

## 许可证

[MIT](LICENSE) © redactly 贡献者

---

<p align="center"><sub>由 <a href="https://nexnexus.com">NEXNEXUS</a> 开发和维护。</sub></p>
