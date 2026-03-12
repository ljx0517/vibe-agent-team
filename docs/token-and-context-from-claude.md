# Token 统计与 Context 大小：从 Claude 进程能拿到什么

## 结论概览

| 信息 | 能否从 Claude 进程直接拿到 | 说明 |
|------|---------------------------|------|
| **单轮 / 累计 Token 统计** | ✅ 能 | 来自进程 stdout 的 JSONL 流与本地 JSONL 日志 |
| **本轮请求的 Context 大小** | ✅ 能 | 即该次 `response` 消息里的 `usage.input_tokens` |
| **「当前会话」总 Context 占用** | ⚠️ 仅能近似 | API 不返回该字段，可用「本轮 input_tokens」或自行累加 |

---

## 1. Token 统计：能直接拿到

### 数据来源

Claude 进程（Claude Code）以 **JSONL** 形式往 **stdout** 输出，每行一个 JSON。当类型为 **`"response"`** 时，会带上本次调用的用量信息：

- `message.usage.input_tokens`：本轮请求的输入 token 数  
- `message.usage.output_tokens`：本轮请求的输出 token 数  
- （若存在）`cache_creation_input_tokens`、`cache_read_input_tokens`：缓存相关

应用侧已经用到了这些数据：

- **实时会话**：后端读取进程 stdout，通过 Tauri 事件 `claude-output:{sessionId}` 把每一行发给前端；前端的 `useClaudeMessages` 会解析 `type === "response"` 且带 `message.usage` 的消息，并通过 `onTokenUpdate(totalTokens)` 回调（见 `src/components/claude-code-session/useClaudeMessages.ts`）。  
  - 会话头部 / 浮动条等处的「tokens」展示，就是基于这些 **逐轮累加** 的结果（如 `ClaudeCodeSession` 的 `totalTokens`、`SessionHeader`、`ExecutionControlBar`）。
- **历史 / 汇总统计**：Claude Code 会把 JSONL 写到本地日志；后端 `src-tauri/src/commands/usage.rs` 中的 `get_all_usage_entries` 会扫描这些文件、解析 `message.usage`，供 **UsageDashboard** 等做按会话/按项目/按日期的 token 与费用统计。

所以：**Token 统计（单轮 + 累计）都可以从 Claude 进程的输出/日志里直接拿到**，无需额外接口。

---

## 2. 「现有 Context 大小」：能拿到什么

这里分两种含义：

### 2.1 本轮请求的 Context 大小（发送给模型的本轮总输入）

- **能直接拿到。**
- Anthropic API 在每次响应的 `usage` 里给出的 **`input_tokens`**，就是「本轮请求里发送给模型的总 token 数」，即「本轮 context 大小」。
- 该值已经包含在 Claude 进程输出的 `response` 消息的 `message.usage.input_tokens` 中，前端/后端只要解析这条消息就能拿到。

若要在 UI 上展示「本轮 context 大小」，只需在收到 `type === "response"` 时，把 `message.usage.input_tokens` 单独展示（或与 output_tokens 一起展示为「in / out」），无需向进程再要任何新接口。

### 2.2 「当前会话」从开始到现在的总 Context 占用

- **不能从 Claude 进程/API 直接拿到。**
- API 只报告「这一轮」的 `input_tokens`，不会给「当前会话累计 context 占用」这样的字段。
- 可行做法：
  - **近似 1**：用「最近一轮的 `input_tokens`」当作「当前 context 大小」展示（因为下一轮请求通常会包含之前对话，所以上一轮的 input 能近似反映当前会话规模）。
  - **近似 2**：在本地按轮次累加——例如对「每轮 input_tokens 的增量」或对「每轮 input_tokens」做某种累计（取决于你是否要严格等于「当前发送的 context 长度」）。  
  无论哪种，都是**应用侧用已有 usage 数据推算**，而不是进程再暴露新数据。

---

## 3. 现有代码里已经暴露/可复用的点

- **实时 token**：`useClaudeMessages` 的 `onTokenUpdate(tokens)` 收到的是「单轮」input+output 的合计；若需要单独「本轮 context（input）」，可在同一处解析 `message.message.usage.input_tokens` 并单独传出去或存 state。
- **单条消息的 usage**：`StreamMessage`、会话导出/复制等已能拿到每条 `message.usage`，可据此在 UI 上展示「in / out / 本轮 context」。
- **历史统计**：`get_usage_stats`、`get_session_stats` 等（`usage.rs`）已从 JSONL 日志解析出 input/output/cache token，可用来做「会话级 / 项目级」的 token 与成本统计。

---

## 4. 若要增强展示（建议）

- **Token 统计**：已有数据源，只需在前端把「本轮 input / 本轮 output / 累计」区分展示即可（必要时在 `useClaudeMessages` 或 session state 里多传一个 `lastInputTokens` / `lastOutputTokens`）。
- **Context 大小**：  
  - 若指「本轮 context」：直接展示 `message.usage.input_tokens`。  
  - 若指「当前会话 context」：用「上一轮或本轮的 `input_tokens`」作为近似值展示，并在 UI 上注明为「约」或「当前请求 context」，避免用户误以为是 API 官方字段。

总结：**Token 统计和「本轮 context 大小」都能从 Claude 进程的输出直接拿到；「当前会话总 context」只能基于已有 usage 在应用侧近似。**

---

## 5. 展示建议（UI/UX）

在现有「累计 total tokens」基础上，建议增加「本轮 in/out」和「当前 context ≈ 上轮 input」的展示，并统一用 Tooltip 说明含义，避免用户误解。

### 5.1 数据层：多传「最后一轮 usage」

- **位置**：`useClaudeMessages` 在收到 `type === "response"` 且 `message.message?.usage` 时，除调用 `onTokenUpdate(totalTokens)` 外，再传出一份「本轮」用量，便于展示 context。
- **建议**：扩展回调或 state，例如：
  - 新增 `onUsageUpdate?: (usage: { input_tokens: number; output_tokens: number }) => void`，在 response 时调用；
  - 或在 `ClaudeCodeSession` 里从 `messages` 取最后一条带 `usage` 的 response，得到 `lastInputTokens` / `lastOutputTokens`，再传给 header 和底部浮动条。
- **含义**：`lastInputTokens` = 上一轮请求的 context 大小（≈ 当前会话在下一轮会占用的 context），`lastOutputTokens` = 上一轮模型输出 token 数。

### 5.2 会话头部（SessionHeader）

- **现状**：右侧有 Session ID + 一个 Badge「X tokens」（累计）。
- **建议**：
  - 保留累计 total，可改为更紧凑的「12.3k tokens」格式（千位用 k）。
  - 若有 `lastInputTokens` / `lastOutputTokens`，可再加一个 Badge 或一段小字，例如：
    - **方案 A**：`Context ≈ 8k`（只展示「当前 context」近似值，即 lastInputTokens）。
    - **方案 B**：`8k in / 4k out`（上轮 in/out，语义清晰）。
  - 用 **Tooltip** 说明：  
    「Total：本会话累计 token。Context ≈ 上轮请求的输入 token 数（约等于当前对话占用的 context 大小）。」
- **组件**：`SessionHeader` 增加可选 props：`lastInputTokens?: number`、`lastOutputTokens?: number`（或统一传 `lastUsage?: { input_tokens, output_tokens }`）。

### 5.3 底部浮动 Token 条（ClaudeCodeSession 内）

- **现状**：右下角圆角条只显示「X tokens」（累计）。
- **建议**：
  - 默认仍显示累计 total（保持简洁）。
  - **悬停（Hover）** 时用 Tooltip 展开说明，例如：  
    「累计：12.3k · 上轮：8k in / 4k out · Context ≈ 8k」
  - 或点击后弹出小 Popover，列出：累计 total、上轮 in、上轮 out、Context ≈ lastInputTokens，并带一句简短说明（同上）。
- 这样不占常驻空间，又能让关心用量和 context 的用户看到细节。

### 5.4 单条消息（StreamMessage）

- **现状**：带 usage 的 assistant/result 消息下方已有「Tokens: X in, Y out」。
- **建议**：
  - 保持「X in, Y out」即可；可选在行末或下一行加一句「Context ≈ X」（即该条的 input_tokens），或通过 **Tooltip** 说明「in = 该轮请求的 context 大小」。
  - 若同一会话内消息很多，可不再在每条下重复「Context ≈」，只在 header/浮动条做「当前 context」即可，避免重复。

### 5.5 文案与格式建议

- **累计**：用「总 token」「累计 X tokens」或「X tokens total」。
- **单轮**：用「X in / Y out」或「输入 X · 输出 Y」。
- **Context**：统一用「Context ≈ X」或「当前 context ≈ X」，并加 Tooltip 注明为「上轮请求的输入 token 数，近似当前会话 context 大小」。
- **大数**：≥ 1000 时用 1.2k、12.3k 等，与现有 `formatTokens`（如 `ExecutionControlBar`）一致。

### 5.6 实现顺序建议

1. 在 `ClaudeCodeSession` 中从 `messages` 计算 `lastUsage`（最后一条带 `message.usage` 的 response）。
2. 把 `lastUsage` 传给 `SessionHeader` 和底部浮动条；Header 增加「Context ≈ lastInputTokens」或「in/out」展示 + Tooltip。
3. 底部浮动条增加 Hover/Popover 的详细用量说明。
4. 若需在单条消息强调「该轮 context」，再在 `StreamMessage` 的 usage 行加一句或 Tooltip。

按以上顺序即可在不改 Claude 进程的前提下，把 token 统计和「当前 context 大小」的展示做得清晰、可落地。  
作者：Jaxon
