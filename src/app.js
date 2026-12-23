const STORAGE_KEY = "nm-desktop.preview-device-id.v2";
const alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const viewRoot = document.querySelector("#view-root");
const modalBackdrop = document.querySelector("#modal-backdrop");
const toast = document.querySelector("#toast");
const topbar = document.querySelector("#topbar");
const hostStateText = document.querySelector("#host-state-text");

let currentPage = "overview";
let codeVisible = false;
let sessionCode = createSessionCode();
let hosting = false;
let allowControl = true;
let longCodeEnabled = false;
let receiveFolderEnabled = false;
let connectMode = "remote";
let toastTimer;

const recentDevices = [
  { name: "Studio-Workstation", number: "482 915 3074", platform: "Windows 桌面端", mode: "远控会话", savedLong: true },
  { name: "Pixel-Arm64", number: "739 204 8815", platform: "Android 移动端", mode: "跨端屏幕共享", savedLong: false }
];

function createDeviceId() {
  const bytes = new Uint32Array(2);
  crypto.getRandomValues(bytes);
  const value = 1_000_000_000 + (bytes[0] % 9_000_000_000);
  return String(value).slice(0, 10);
}

function getDeviceId() {
  try {
    let id = localStorage.getItem(STORAGE_KEY);
    if (!id || !/^\d{10}$/.test(id)) {
      id = createDeviceId();
      localStorage.setItem(STORAGE_KEY, id);
    }
    return id;
  } catch {
    return createDeviceId();
  }
}

function formatDeviceId(raw) {
  return `${raw.slice(0, 3)} ${raw.slice(3, 6)} ${raw.slice(6)}`;
}

function createSessionCode() {
  const bytes = new Uint8Array(8);
  crypto.getRandomValues(bytes);
  return [...bytes].map((byte) => alphabet[byte % alphabet.length]).join("");
}

const deviceId = getDeviceId();

function updateHostHeader() {
  hostStateText.textContent = hosting
    ? (allowControl ? "本机已开放 · 允许远程操作" : "本机已开放 · 仅允许查看")
    : "本机未开放连接";
  hostStateText.classList.toggle("is-online", hosting);
}

function footer() {
  return `<footer class="page-footer">
    <span>NM Desktop · Windows 与 Android 统一架构界面预览</span>
    <span>端到端 QUIC 传输与 SPAKE2 双向验证</span>
  </footer>`;
}

function overviewView() {
  return `
    <div class="page-header">
      <div>
        <h1>跨设备桌面与移动端，即刻直连</h1>
        <p>采用统一凭据、十位硬件设备编号与端到端加密流传输，让 Windows 与 arm64 Android 无缝协同控制与互传文件。</p>
      </div>
    </div>

    <div class="workspace-grid">
      <section class="glass-surface">
        <div class="surface-head">
          <div>
            <h2>本机连接授权</h2>
            <p>开启后，伙伴设备可通过连接凭据与验证码安全接入本机。</p>
          </div>
          <button class="glass-control" type="button" data-modal="ticket">查看票据</button>
        </div>

        <div class="credential-split">
          <div class="credential-zone">
            <div class="zone-header">
              <span class="zone-label">本机设备编号</span>
              <button class="glass-control" type="button" data-copy-id>复制</button>
            </div>
            <strong class="display-number">${formatDeviceId(deviceId)}</strong>
          </div>

          <div class="credential-zone">
            <div class="zone-header">
              <span class="zone-label">临时验证码</span>
              <div class="zone-actions">
                <button class="glass-control" type="button" data-toggle-code>${codeVisible ? "隐藏" : "显示"}</button>
                <button class="glass-control" type="button" data-refresh-code>刷新</button>
              </div>
            </div>
            <strong class="display-number ${codeVisible ? "is-accent" : "is-masked"}">${codeVisible ? sessionCode : "••••••••"}</strong>
          </div>
        </div>

        <div class="host-options">
          <div class="option-row">
            <div class="option-copy">
              <strong>允许对方操作本机</strong>
              <span>关闭时仅共享实时画面，不接收远端键鼠或触控输入。</span>
            </div>
            <label class="switch-label" aria-label="允许对方操作本机">
              <input class="switch-input" type="checkbox" data-toggle-control ${allowControl ? "checked" : ""} ${hosting ? "disabled" : ""} />
              <span class="switch-track"><span class="switch-thumb"></span></span>
            </label>
          </div>

          <div class="option-row">
            <div class="option-copy">
              <strong>长期验证码</strong>
              <span>${longCodeEnabled ? "已启用 Argon2id 派生长期口令，可供受信任设备自动重连。" : "未启用，当前仅接受当次有效的临时验证码。"}</span>
            </div>
            <button class="glass-control" type="button" data-toggle-long ${hosting ? "disabled" : ""}>${longCodeEnabled ? "关闭" : "设置"}</button>
          </div>
        </div>

        <div class="host-footer">
          <button class="cta-button ${hosting ? "is-stop" : ""}" type="button" data-toggle-host>${hosting ? "停止本机连接" : "允许连接本机"}</button>
          <span class="zone-label">${hosting ? "等待已验证的伙伴接入" : "连接服务当前处于关闭状态"}</span>
        </div>
      </section>

      <section class="glass-surface">
        <div class="surface-head">
          <div>
            <h2>连接伙伴设备</h2>
            <p>输入曾连接过的十位设备编号，或粘贴对方当前的连接凭据。</p>
          </div>
        </div>

        <form class="connect-bar" data-connect-form>
          <input
            class="connect-field"
            name="target"
            autocomplete="off"
            spellcheck="false"
            placeholder="输入十位设备编号或粘贴连接凭据"
            aria-label="伙伴设备编号或连接凭据"
          />
          <button class="cta-button" type="submit">发起连接</button>
        </form>

        <div class="mode-selector" role="radiogroup" aria-label="连接模式选择">
          <div class="mode-option">
            <input class="mode-radio" type="radio" name="connect-mode" id="mode-remote" value="remote" ${connectMode === "remote" ? "checked" : ""} />
            <label class="mode-label" for="mode-remote"><strong>远程控制</strong>操控画面</label>
          </div>
          <div class="mode-option">
            <input class="mode-radio" type="radio" name="connect-mode" id="mode-watch" value="watch" ${connectMode === "watch" ? "checked" : ""} />
            <label class="mode-label" for="mode-watch"><strong>观看模式</strong>仅看屏幕</label>
          </div>
          <div class="mode-option">
            <input class="mode-radio" type="radio" name="connect-mode" id="mode-send" value="send" ${connectMode === "send" ? "checked" : ""} />
            <label class="mode-label" for="mode-send"><strong>文件传输</strong>跨端直传</label>
          </div>
          <div class="mode-option">
            <input class="mode-radio" type="radio" name="connect-mode" id="mode-ping" value="ping" ${connectMode === "ping" ? "checked" : ""} />
            <label class="mode-label" for="mode-ping"><strong>测试延迟</strong>检查链路</label>
          </div>
        </div>

        <p class="status-note">Windows 与 arm64 Android 共享统一的 NMV2 可靠视频流、键鼠触控指令与最大 1 GiB 完整性校验文件传输。</p>
      </section>

      <section class="glass-surface">
        <div class="surface-head">
          <div>
            <h2>最近连接设备</h2>
            <p>连接成功后自动保存设备名称、十位编号与最新凭据。</p>
          </div>
        </div>

        <ul class="recent-list">
          ${recentDevices.map((item) => `
            <li class="recent-item">
              <div class="recent-meta">
                <strong>${item.name} · ${item.number}</strong>
                <span>${item.platform} · ${item.mode}${item.savedLong ? " · 已加密记住长期验证码" : ""}</span>
              </div>
              <button class="glass-control" type="button" data-quick-connect="${item.number}">重连</button>
            </li>
          `).join("")}
        </ul>
      </section>

      <section class="glass-surface">
        <div class="surface-head">
          <div>
            <h2>连接与安全状态</h2>
            <p>所有会话均在本地完成密钥保护与口令确认。</p>
          </div>
        </div>

        <div class="status-matrix">
          <div class="matrix-cell">
            <span>会话保护</span>
            <strong>QUIC 与 SPAKE2 加密</strong>
          </div>
          <div class="matrix-cell">
            <span>文件接收状态</span>
            <strong>${receiveFolderEnabled ? "已选定接收目录" : "接收已关闭"}</strong>
          </div>
          <div class="matrix-cell">
            <span>认证方式</span>
            <strong>${longCodeEnabled ? "临时码与长期码" : "临时验证码"}</strong>
          </div>
          <div class="matrix-cell">
            <span>跨端协议</span>
            <strong>Windows 与 Android 互通</strong>
          </div>
        </div>
      </section>
    </div>
    ${footer()}`;
}

function devicesView() {
  return `
    <div class="page-header">
      <div>
        <h1>最近连接与受信任设备</h1>
        <p>在 Windows 与 Android 端均支持双击或点按历史记录直连，无需重复索取长连接凭据。</p>
      </div>
    </div>

    <section class="glass-surface">
      <div class="surface-head">
        <div>
          <h2>已记录的伙伴设备</h2>
          <p>长期验证码通过系统级安全存储绑定到单一节点公钥，可随时单独清除。</p>
        </div>
      </div>

      <ul class="recent-list">
        ${recentDevices.map((item) => `
          <li class="recent-item">
            <div class="recent-meta">
              <strong>${item.name} · ${item.number}</strong>
              <span>${item.platform} · ${item.savedLong ? "已绑定长期验证码（DPAPI / Keystore 保护）" : "仅使用单次临时验证码"}</span>
            </div>
            <button class="cta-button" type="button" data-quick-connect="${item.number}">立即连接</button>
          </li>
        `).join("")}
      </ul>
    </section>
    ${footer()}`;
}

function securityView() {
  return `
    <div class="page-header">
      <div>
        <h1>端到端安全与身份保护</h1>
        <p>节点私钥与长期口令从不离开本机安全存储，每次连接均执行双向零知识口令确认。</p>
      </div>
    </div>

    <section class="glass-surface">
      <div class="surface-head">
        <div>
          <h2>本机安全机制</h2>
          <p>Windows 端采用 DPAPI 用户级加密，Android 端采用硬件级 Android Keystore AES-GCM 保护。</p>
        </div>
      </div>

      <div class="settings-list">
        <div class="setting-row">
          <div>
            <strong>持久化 Ed25519 节点身份</strong>
            <p>用于建立 TLS 1.3 加密传输通道，并与保存的伙伴记录做严格公钥一致性核验。</p>
          </div>
          <span class="setting-state">本机硬件保护</span>
        </div>
        <div class="setting-row">
          <div>
            <strong>SPAKE2 双向验证码确认</strong>
            <p>临时验证码与 Argon2id 长期验证码均不在网络中明文传输，连续错误自动限速。</p>
          </div>
          <span class="setting-state">全程启用</span>
        </div>
        <div class="setting-row">
          <div>
            <strong>SHA-256 文件完整性核验</strong>
            <p>跨端传输文件先写入临时分片并完成全量哈希校验，通过后才原子落盘且拒绝覆盖同名文件。</p>
          </div>
          <span class="setting-state">自动校验</span>
        </div>
      </div>
    </section>
    ${footer()}`;
}

function settingsView() {
  return `
    <div class="page-header">
      <div>
        <h1>跨端连接与接收设置</h1>
        <p>统一管理 Windows 与 arm64 Android 的文件接收目录、画面自适应码率与远程操作权限。</p>
      </div>
    </div>

    <section class="glass-surface">
      <div class="surface-head">
        <div>
          <h2>本机服务配置</h2>
          <p>修改接收目录或权限后，重新开放本机连接即可生效。</p>
        </div>
      </div>

      <div class="settings-list">
        <div class="setting-row">
          <div>
            <strong>文件传输接收目录</strong>
            <p>${receiveFolderEnabled ? "当前已开启接收，远端发送的文件校验通过后将保存至选定目录。" : "当前未开启文件接收，远端发起的文件传输请求将被安全拒绝。"}</p>
          </div>
          <button class="glass-control" type="button" data-toggle-receive>${receiveFolderEnabled ? "关闭文件接收" : "启用接收目录"}</button>
        </div>
        <div class="setting-row">
          <div>
            <strong>自适应视频流传输</strong>
            <p>优先协商 NMV2 可靠 QUIC 视频流并携带设备信息，根据实时往返延迟动态调节码率与帧率。</p>
          </div>
          <span class="setting-state">NMV2 自适应</span>
        </div>
        <div class="setting-row">
          <div>
            <strong>Android 移动端控制适配</strong>
            <p>支持横竖屏无缝切换观看桌面、无障碍手势注入与专用远程输入法文字直输。</p>
          </div>
          <span class="setting-state">arm64 已就绪</span>
        </div>
      </div>
    </section>
    ${footer()}`;
}

function render(page = currentPage) {
  currentPage = page;
  document.querySelectorAll(".nav-link").forEach((button) => {
    button.classList.toggle("is-active", button.dataset.page === page);
  });
  const views = {
    overview: overviewView,
    devices: devicesView,
    security: securityView,
    settings: settingsView
  };
  viewRoot.innerHTML = views[page]();
  updateHostHeader();
}

function openModal(title, copy, detail = "") {
  document.querySelector("#modal-title").textContent = title;
  document.querySelector("#modal-copy").textContent = copy;
  const detailNode = document.querySelector("#modal-detail");
  detailNode.hidden = !detail;
  detailNode.textContent = detail;
  modalBackdrop.hidden = false;
  document.querySelector(".modal-close").focus();
}

function closeModal() {
  modalBackdrop.hidden = true;
}

function showToast(message) {
  toast.textContent = message;
  toast.classList.add("is-visible");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toast.classList.remove("is-visible"), 2400);
}

window.addEventListener("scroll", () => {
  topbar.classList.toggle("is-scrolled", window.scrollY > 8);
}, { passive: true });

document.addEventListener("change", (event) => {
  if (event.target.matches("[data-toggle-control]")) {
    allowControl = event.target.checked;
    updateHostHeader();
    showToast(allowControl ? "已允许伙伴设备操作本机" : "已切换为仅允许查看屏幕");
    return;
  }
  if (event.target.matches("input[name='connect-mode']")) {
    connectMode = event.target.value;
  }
});

document.addEventListener("click", async (event) => {
  const pageTarget = event.target.closest("[data-page]");
  if (pageTarget) {
    event.preventDefault();
    render(pageTarget.dataset.page);
    return;
  }
  if (event.target.closest("[data-copy-id]")) {
    try {
      await navigator.clipboard.writeText(deviceId);
      showToast("已复制本机十位设备编号");
    } catch {
      openModal("本机设备编号", "请复制以下十位设备编号用于已连接设备的快速识别：", formatDeviceId(deviceId));
    }
    return;
  }
  if (event.target.closest("[data-toggle-code]")) {
    codeVisible = !codeVisible;
    render(currentPage);
    return;
  }
  if (event.target.closest("[data-refresh-code]")) {
    sessionCode = createSessionCode();
    codeVisible = true;
    render(currentPage);
    showToast("已刷新临时验证码");
    return;
  }
  if (event.target.closest("[data-toggle-long]")) {
    longCodeEnabled = !longCodeEnabled;
    render(currentPage);
    showToast(longCodeEnabled ? "已启用长期验证码示例状态" : "已关闭长期验证码");
    return;
  }
  if (event.target.closest("[data-toggle-host]")) {
    hosting = !hosting;
    render(currentPage);
    showToast(hosting ? "已模拟开放本机连接" : "已停止本机连接");
    return;
  }
  if (event.target.closest("[data-toggle-receive]")) {
    receiveFolderEnabled = !receiveFolderEnabled;
    render(currentPage);
    showToast(receiveFolderEnabled ? "已启用文件接收目录" : "已关闭文件接收");
    return;
  }
  const quick = event.target.closest("[data-quick-connect]");
  if (quick) {
    openModal(
      "界面设计预览",
      "当前浏览器页面为 Gemini 设计工作流构建的毛玻璃 UI 原型。请运行桌面上的 NM-Desktop.exe 或 Android 端安装包发起真实的端到端加密远控与文件传输。",
      `目标设备编号：${quick.dataset.quickConnect}`
    );
    return;
  }
  if (event.target.closest("[data-modal='ticket']")) {
    openModal(
      "本机连接凭据",
      hosting
        ? "在 Windows 或 Android 客户端开放连接后，Rust 网络核心会签发包含节点公钥与中继路径的实时票据。"
        : "请先点击「允许连接本机」启动网络端点，随后即可复制连接凭据发送给伙伴设备。",
      hosting ? `本机设备编号：${formatDeviceId(deviceId)}` : ""
    );
    return;
  }
  if (event.target.closest(".modal-close") || event.target.closest(".modal-action") || event.target === modalBackdrop) {
    closeModal();
  }
});

document.addEventListener("submit", (event) => {
  const form = event.target.closest("[data-connect-form]");
  if (!form) return;
  event.preventDefault();
  const raw = String(new FormData(form).get("target") ?? "").trim();
  if (!raw) {
    showToast("请输入十位设备编号或粘贴连接凭据");
    return;
  }
  const modeNames = { remote: "远程控制", watch: "观看模式", send: "文件传输", ping: "测试延迟" };
  openModal(
    `准备发起${modeNames[connectMode] || "远程连接"}`,
    "浏览器原型已完成目标格式校验。真实连接由原生 Windows 与 arm64 Android 客户端中的 Iroh QUIC 核心执行。",
    raw
  );
});

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !modalBackdrop.hidden) closeModal();
});

render("overview");
