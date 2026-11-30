import styles from "./components/base.css";
import "./utils.js";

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
}).then((data) => (window.glorp = data));

document.addEventListener(
	"DOMContentLoaded",
	() => {
		// load noticeable style changes and stuff that requires hooks earlier
		window.localStorage.setItem("cont_shoot1Key_alt", "131");
		import("./modules/gameFpsLimit.js");

		const baseCSS = document.createElement("style");
		baseCSS.textContent = styles;
		document.head.append(baseCSS);

		hook(HTMLCanvasElement, "addEventListener", (args) => {
			const [type, listener] = args;
			if (type === "wheel") window.glorp.handleMouseWheel = (deltaY) => listener(new WheelEvent("wheel", { deltaY }));
		});

		window.chrome.webview.addEventListener("message", (event) => {
			if (event.data?.mouseWheel !== undefined) window.glorp.handleMouseWheel?.(event.data.mouseWheel);
		});

		hook(HTMLCanvasElement, "requestPointerLock", function (args, original) {
			window.chrome.webview.postMessage({ type: "drag", value: false });
			window.chrome.webview.postMessage({ type: "throttle", status: "game" });

			return original.call(this, { ...args[0], unadjustedMovement: window.glorp?.settings?.data?.rawInput });
		});

		document.addEventListener("pointerlockchange", () => {
			if (!document.pointerLockElement) {
				window.chrome.webview.postMessage({ type: "drag", value: true });
				window.chrome.webview.postMessage({ type: "throttle", status: "menu" });
			} else {
				// JUST in case showWindow ids or requestPointerLock hook misses transition
				window.chrome.webview.postMessage({ type: "throttle", status: "game" });
			}
		});

		if (window.glorp?.settings?.data?.cleanUI) {
			import("./components/clean.css").then((css) => {
				const cleanCSS = document.createElement("style");
				cleanCSS.id = "glorp_cleanCSS";
				cleanCSS.textContent = css.default;
				document.head.append(cleanCSS);
			});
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
		document.querySelector("#compBtnLst").innerHTML += `
		    <div class="compMenBtnS" onmouseenter='SOUND.play("tick_0",.1)' style="background-color: #f5479b" onclick="playSelect(),showWindow(4)"> <span class="material-icons" style="color:#fff;font-size:40px;vertical-align:middle;margin-bottom:12px">color_lens</span></div>
		    <div class="compMenBtnS" onmouseenter='SOUND.play("tick_0",.1)' style="background-color: #5ce05a" onclick="playSelect(),window.openRankedMenu()"><span class="material-icons" style="color:#fff;font-size:40px;vertical-align:middle;margin-bottom:12px">star</span></div>`;

		// classic social button
		let svelteCode;
		for (const cl of document.querySelector("#clientExit .menuItemTitle").classList) {
			if (cl.startsWith("svelte-")) {
				svelteCode = cl;
				break;
			}
		}

		document
			.querySelector("#menuItemContainer")
			.lastElementChild?.insertAdjacentHTML(
				"beforebegin",
				`<div onclick="window.open('./social.html')" class="menuItem ${svelteCode}"><span class="material-icons-outlined menuItemIcon ${svelteCode}">open_in_new</span><div class="menuItemTitle ${svelteCode}">Classic Social</div></div>`,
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
		if (window.glorp?.settings?.data?.hsSound) import("./modules/hsSound.js");
		if (window.glorp?.settings?.data?.betterChat) import("./modules/betterChat.js");
		if (window.glorp?.settings?.data?.hpEnemyCounter) import("./modules/hpEnemyCounter.js");
		if (window.glorp?.settings?.data?.accountManager) import("./modules/accountManager.js");
		if (window.glorp?.settings?.data?.showPing) import("./modules/showPing.js");
		if (window.glorp?.settings?.data?.realPing) import("./modules/realPing.js");
		if (window.glorp?.settings?.data?.exitButton) document.querySelector("#clientExit").style.display = "flex";
		if (window.glorp?.settings?.data?.renderStats) import("./modules/renderFps.js");

		if (window.glorp?.settings?.data?.rampBoost && !window.checkCompMode()) {
			window.chrome.webview.postMessage({ type: "toggle-rboost", value: true });

			const gameUpdateListener = (event) => {
				if (event.data?.type === "game-updated")
					setTimeout(() => {
						if (window.checkCompMode()) {
							window.chrome.webview.removeEventListener("message", gameUpdateListener);
							window.chrome.webview.postMessage({ type: "toggle-rboost", value: false });
						}
					}, 2000);
			};

			window.chrome.webview.addEventListener("message", gameUpdateListener);
		}

		if (window.glorp?.settings.data?.hideBundles) {
			const origBundlePopup = window.bundlePopup;
			window.bundlePopup = (...args) => {
				const windowHolder = document.querySelector("#windowHolder");
				if (
					windowHolder &&
					windowHolder.style.display !== "none" &&
					document.querySelector("#windowHeader").textContent === "Store"
				)
					origBundlePopup(...args);
			};
		}

		setTimeout(() => {
			if (sessionStorage.getItem("justLaunched") === "true" && window.glorp?.launchArgs)
				window.glorp.parseArgs(window.glorp.launchArgs);
		}, 2000);

		if (window.glorp?.settings.data?.autoSpec) {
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

		if (window.glorp?.settings.data?.discordRPC) {
			window.chrome.webview.addEventListener("message", (event) => {
				if (event.data?.type !== "game-updated") return;
				setTimeout(() => {
					const gameStatus = window.getGameActivity();
					window.chrome.webview.postMessage({ type: "rpc-update", mode: gameStatus.mode, map: gameStatus.map });
				}, 2000);
			});
		}

		if (window.glorp?.settings.data?.textSelect) {
			const textSelectCSS = document.createElement("style");
			textSelectCSS.id = "textSelectCSS";
			textSelectCSS.textContent = "#chatHolder * { user-select: text }";
			document.head.append(textSelectCSS);
		}

		if (window.glorp?.settings.data?.menuTimer) {
			import("./components/menuTimer.css").then((module) => {
				const menuTimerCSS = document.createElement("style");
				menuTimerCSS.id = "glorp_menuTimerCSS";
				menuTimerCSS.textContent = module.default;
				document.head.append(menuTimerCSS);
			});
		}
	},
});
