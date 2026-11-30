import cSettings from "../cSettings.json";

const debounceTimers = new Map();

const MODULE_LOADERS = {
	hsSound: () => import("./modules/hsSound.js"),
	betterChat: () => import("./modules/betterChat.js"),
	hpEnemyCounter: () => import("./modules/hpEnemyCounter.js"),
	accountManager: () => import("./modules/accountManager.js"),
	showPing: () => import("./modules/showPing.js"),
	realPing: () => import("./modules/realPing.js"),
	renderStats: () => import("./modules/renderFps.js"),
};

const BUTTON_ACTIONS = {
	swapper: () => window.chrome.webview.postMessage({ type: "open", target: "swapper" }),
	blocklist: () => window.chrome.webview.postMessage({ type: "open", target: "blocklist" }),
	userscripts: () => window.chrome.webview.postMessage({ type: "open", target: "userscripts" }),
	clearCache: () => {
		if (!confirm("Are you sure you want to clear cache and local storage?")) return;
		localStorage.clear();
		sessionStorage.clear();
		window.chrome.webview.postMessage({ type: "clear-cache" });
	},
	showChangelog: () => window.glorp.showChangelogPopup(window.glorp.version),
};

window.glorp.settings.runAction = (id) => BUTTON_ACTIONS[id]?.();

window.glorp.settings.changeSetting = (id, value, slider) => {
	if (value === "") return;
	const inputEl = document.querySelector(`#${id}`);
	if (inputEl) inputEl.value = value;

	if (typeof value === "string") {
		const numberRegex = /^-?\d*\.?\d+$/;
		if (numberRegex.test(value)) {
			if (value.includes(".")) value = Math.round(Number.parseFloat(value) * 100) / 100;
			else value = Number.parseInt(value, 10);
		}
	}

	const sliderInput = document.querySelector(`#slid_input_${id}`);
	if (sliderInput && slider) {
		sliderInput.value = value;

		const existingTimer = debounceTimers.get(id);
		if (existingTimer) clearTimeout(existingTimer);

		debounceTimers.set(
			id,
			setTimeout(() => {
				window.glorp.settings.data[id] = value;
				window.chrome.webview.postMessage({ type: "set-config", setting: id, value });
				debounceTimers.delete(id);
			}, 500),
		);
		return;
	}

	switch (id) {
		case "obsCapturePlugin":
			if (
				value &&
				!confirm(
					"Install the Glorp Capture plugin into OBS? OBS must be closed, and Windows may ask for administrator permission.",
				)
			) {
				const checkbox = document.querySelector("#obsCapturePlugin");
				if (checkbox) checkbox.checked = false;
				return;
			}
			window.chrome.webview.postMessage({ type: "obs-plugin", value });
			break;
		case "rampBoost":
			if (value) {
				if (!window.checkCompMode()) window.chrome.webview.postMessage({ type: "toggle-rboost", value: true });
			} else window.chrome.webview.postMessage({ type: "toggle-rboost", value: false });
			break;
		case "exitButton": {
			const exitBtn = document.querySelector("#clientExit");
			if (exitBtn) exitBtn.style.display = value ? "flex" : "none";
			break;
		}
		case "menuTimer":
			setStyle("glorp_menuTimerCSS", () => import("./components/menuTimer.css"), value);
			break;
		case "cleanUI":
			setStyle("glorp_cleanCSS", () => import("./components/clean.css"), value);
			break;
		case "textSelect":
			setStyle("glorp_textSelectCSS", "#chatHolder * { user-select: text }", value);
			break;
	}

	const toggleFunctionName = `toggle${id.charAt(0).toUpperCase() + id.slice(1)}`;
	const toggleFn = window.glorp.settings[toggleFunctionName];
	if (typeof toggleFn === "function") toggleFn(value);
	else if (value) MODULE_LOADERS[id]?.();

	window.glorp.settings.data[id] = value;
	window.chrome.webview.postMessage({ type: "set-config", setting: id, value });
};

class SettingsManager {
	constructor() {
		this.settingsWindow = window.windows[0];
		this.init();
	}
	init() {
		const origGetSettings = this.settingsWindow.getSettings;
		this.settingsWindow.getSettings = (...args) =>
			origGetSettings.call(this.settingsWindow, ...args).replace(/^<\/div>/, "") + this.getCSettings();

		this.settingsWindow.getCSettings = () => this.getCSettings();
		window.chrome.webview.addEventListener("message", (event) => {
			const response = event.data;
			if (response?.type !== "obs-plugin") return;
			if (!response.ok) {
				window.glorp.settings.data.obsCapturePlugin = false;
				const checkbox = document.querySelector("#obsCapturePlugin");
				if (checkbox) checkbox.checked = false;
			}
			window.glorp.showNotification(response.message, false, 5);
		});
	}

	searchMatches(setting) {
		const query = (this.settingsWindow.settingSearch || "").toLowerCase();
		return (setting.name || "").toLowerCase().includes(query) || (setting.category || "").toLowerCase().includes(query);
	}

	generateHtml(option) {
		const value = window.glorp.settings.data[option.id];
		switch (option.type) {
			// biome-ignore format: it looks like straight ass when biome formats it
			case "checkbox":
				return `<label class='switch'>
									<input id="${option.id}" type='checkbox'
										onclick='window.glorp.settings.changeSetting("${option.id}", this.checked, false)'
										${value ? "checked" : ""}>
										<span class='slider'></span>
								</label>
                ${option.button
						? `<div class="settingsBtn" style="margin-right: 20px; width: auto" onclick='window.glorp.settings.runAction("${option.id}")'>${option.button}</div>`
						: ""
					}`;
			// biome-ignore format: see above
			case "slider":
				return `<input type="number" class="sliderVal" id="slid_input_${option.id}" min="${option.min}" value="${value ?? option.min}"
								step="${option.step}" oninput='window.glorp.settings.changeSetting("${option.id}", this.value, true)' style="margin-right:0px;border-width:0px">
								<div class="slidecontainer" style="margin-top: -8px;"><input type="range" id="${option.id}" min="${option.min}" max="${option.max}"
								step="${option.step}" value="${value ?? option.min}" class="sliderM" oninput='window.glorp.settings.changeSetting("${option.id}", this.value, true)'></div>`;
			// biome-ignore format: see above
			case "select":
				return `<select id="${option.id}" class="inputGrey2" onchange='window.glorp.settings.changeSetting("${option.id}", this.value, false)'>
							${option.options.map((opt) => `<option value="${opt}" ${opt === value ? "selected" : ""}>${opt}</option>`).join("")}</select>`;
			case "none":
				return option.button
					? `<div class="settingsBtn" style="margin-right: 20px; width: auto" onclick='window.glorp.settings.runAction("${option.id}")'>${option.button}</div>`
					: "";
		}
	}

	getCSettings() {
		if (
			this.settingsWindow.tabs.advanced.length !== this.settingsWindow.tabIndex + 1 &&
			!this.settingsWindow.settingSearch
		)
			return "";

		let tempHTML = "<div class='glorpSettings'>";
		let previousCategory = null;

		for (const entry of Object.keys(cSettings)) {
			const setting = cSettings[entry];
			setting.html = this.generateHtml(setting);

			if (this.settingsWindow.settingSearch && !this.searchMatches(setting)) continue;

			if (previousCategory !== setting.category) {
				if (previousCategory) tempHTML += "</div>";

				previousCategory = setting.category;
				tempHTML += `<div class='setHed' id="setHed_glorp_${setting.category}" onclick='window.windows[0].collapseFolder(this)'>
										<span class='material-icons plusOrMinus'>keyboard_arrow_down</span> ${setting.category}</div>
										<div class='setBodH' id="setBod_glorp_${setting.category}">`;
			}

			tempHTML += `<div class='settName' ${setting.description ? `title="${setting.description}"` : ""}>
								${setting.name}
								${setting.needsRestart ? ' <span style="color: #eb5656" title="Requires Restart">*</span>' : ""}
								${setting.needsRefresh ? ' <span style="color: #3244a8" title="Requires Refresh">*</span>' : ""}
								${setting.html}</div>`;
		}

		return tempHTML ? `${tempHTML}</div></div></div>` : "";
	}
}

new SettingsManager();
