import styles from "./components/base.css";
import { setMoveListenersPaused } from "./modules/pauseMoveEvents.js";
import "./utils.js";

const dispatchEvent = EventTarget.prototype.dispatchEvent;
const wheelTargets = new Set();
const handleMouseWheel = (deltaY) => {
	if (!deltaY) return;
	const wheelDeltaY = Math.sign(deltaY) * Math.max(1, Math.round(Math.abs(deltaY) * 120));
	for (const target of wheelTargets) {
		dispatchEvent.call(target, new WheelEvent("wheel", { deltaY, wheelDeltaY }));
	}
};

let initialLoad = true;
window.OffCliV = true;
window.closeClient = () => window.chrome.webview.postMessage({ type: "close" });

window.glorp = new Promise((resolve) => {
	function handler(event) {
		if (event?.data?.settings || event?.data?.version) {
			window.chrome.webview.removeEventListener("message", handler);
			resolve(event.data);
		}
	}

	window.chrome.webview.addEventListener("message", handler);
	window.chrome.webview.postMessage({ type: "get-info" });
}).then((data) => {
	data.handleMouseWheel = handleMouseWheel;
	if (data.settings) {
		data.settings.toggleRawInput = (enabled) =>
			setMoveListenersPaused(Boolean(document.pointerLockElement) && Boolean(enabled));
	}
	window.glorp = data;
	return data;
});

document.addEventListener(
	"DOMContentLoaded",
	() => {
		// load noticeable style changes and stuff that requires hooks earlier
		window.localStorage.setItem("cont_shoot1Key_alt", "131");
		import("./modules/gameFpsLimit.js");

		const baseCSS = document.createElement("style");
		baseCSS.textContent = styles;
		document.head.append(baseCSS);

		hook(HTMLCanvasElement, "addEventListener", function (args) {
			if (args[0] === "wheel") wheelTargets.add(this);
		});

		window.chrome.webview.addEventListener("message", (event) => {
			if (event.data?.mouseWheel !== undefined) handleMouseWheel(event.data.mouseWheel);
		});

		hook(HTMLCanvasElement, "requestPointerLock", function (args, original) {
			window.chrome.webview.postMessage({ type: "drag", value: false });
			window.chrome.webview.postMessage({ type: "throttle", status: "game" });

			return original.call(this, { ...args[0], unadjustedMovement: window.glorp?.settings?.data?.rawInput });
		});

		document.addEventListener("pointerlockchange", () => {
			const locked = Boolean(document.pointerLockElement);
			setMoveListenersPaused(locked && Boolean(window.glorp?.settings?.data?.rawInput));

			if (!locked) {
				window.chrome.webview.postMessage({ type: "drag", value: true });
				window.chrome.webview.postMessage({ type: "throttle", status: "menu" });
			} else {
				// JUST in case showWindow ids or requestPointerLock hook misses transition
				window.chrome.webview.postMessage({ type: "throttle", status: "game" });
			}
		});

		if (window.glorp?.settings?.data?.cleanUI) {
			setStyle("glorp_cleanCSS", () => import("./components/clean.css"), true);
		}
	},
	{ once: true },
);

Object.defineProperty(window, "gameLoaded", {
	async set(value) {
		if (!value) return;

		// wait for window.glorp to resolve
		if (window.glorp instanceof Promise) await window.glorp;

		if (!initialLoad) return;
		if (sessionStorage.getItem("justLaunched") === null) sessionStorage.setItem("justLaunched", true);
		else sessionStorage.setItem("justLaunched", false);

		initialLoad = false;
		// console is disabled without this
		localStorage.setItem("logs", true);

		window.windows[0].toggleType({ checked: true });

		// append ranked and mod button to comp host ui
		document.querySelector("#compBtnLst")?.insertAdjacentHTML(
			"beforeend",
			`<div class="compMenBtnS" onmouseenter='SOUND.play("tick_0",.1)' style="background-color: #f5479b" onclick="playSelect(),showWindow(4)"><span class="material-icons" style="color:#fff;font-size:40px;vertical-align:middle;margin-bottom:12px">color_lens</span></div>
			 <div class="compMenBtnS" onmouseenter='SOUND.play("tick_0",.1)' style="background-color: #5ce05a" onclick="playSelect(),window.openRankedMenu()"><span class="material-icons" style="color:#fff;font-size:40px;vertical-align:middle;margin-bottom:12px">star</span></div>`,
		);

		// classic social button
		const svelteCode = Array.from(document.querySelector("#clientExit .menuItemTitle")?.classList ?? []).find((cl) =>
			cl.startsWith("svelte-"),
		);

		document
			.querySelector("#menuItemContainer")
			?.lastElementChild?.insertAdjacentHTML(
				"beforebegin",
				`<div onclick="window.open('./social.html')" class="menuItem ${svelteCode ?? ""}"><span class="material-icons-outlined menuItemIcon ${svelteCode ?? ""}">open_in_new</span><div class="menuItemTitle ${svelteCode ?? ""}">Classic Social</div></div>`,
			);
		import("./notifications.js");
		import("./settings.js");
		import("./modules/changelog.js");
		import("./modules/externalQueue.js");
		import("./modules/bpClaimAll.js");
		import("./modules/args.js");
		import("./modules/fixes.js");
		import("./modules/rankProgress.js");
		import("./modules/importSettings.js");
		const settings = window.glorp?.settings?.data;
		if (settings?.hsSound) import("./modules/hsSound.js");
		if (settings?.betterChat) import("./modules/betterChat.js");
		if (settings?.hpEnemyCounter) import("./modules/hpEnemyCounter.js");
		if (settings?.accountManager) import("./modules/accountManager.js");
		if (settings?.showPing) import("./modules/showPing.js");
		if (settings?.realPing) import("./modules/realPing.js");
		if (settings?.renderStats) import("./modules/renderFps.js");
		const exitBtn = document.querySelector("#clientExit");
		if (settings?.exitButton && exitBtn) exitBtn.style.display = "flex";

		if (settings?.rampBoost && !window.checkCompMode()) {
			window.chrome.webview.postMessage({ type: "toggle-rboost", value: true });
			onCompGameReady(() => window.chrome.webview.postMessage({ type: "toggle-rboost", value: false }));
		}

		if (settings?.hideBundles) {
			hook(window, "bundlePopup", function (args, original) {
				const windowHolder = document.querySelector("#windowHolder");
				if (
					windowHolder &&
					windowHolder.style.display !== "none" &&
					document.querySelector("#windowHeader")?.textContent === "Store"
				)
					return original.apply(this, args);
			});
		}

		setTimeout(() => {
			if (sessionStorage.getItem("justLaunched") === "true" && window.glorp?.launchArgs)
				window.glorp.parseArgs(window.glorp.launchArgs);
		}, 2000);

		if (settings?.autoSpec) {
			const trySetSpect = () => {
				const activity = window.getGameActivity();
				if (activity.map === null) {
					setTimeout(trySetSpect, 100);
					return;
				}
				if (!activity.custom) window.setSpect(true);
			};
			trySetSpect();
		}

		if (settings?.discordRPC) {
			window.chrome.webview.addEventListener("message", (event) => {
				if (event.data?.type !== "game-updated") return;
				setTimeout(() => {
					const gameStatus = window.getGameActivity();
					window.chrome.webview.postMessage({ type: "rpc-update", mode: gameStatus.mode, map: gameStatus.map });
				}, 2000);
			});
		}

		if (settings?.textSelect) setStyle("glorp_textSelectCSS", "#chatHolder * { user-select: text }", true);
		if (settings?.menuTimer) setStyle("glorp_menuTimerCSS", () => import("./components/menuTimer.css"), true);
	},
});
