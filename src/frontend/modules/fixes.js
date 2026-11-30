window.chrome.webview.postMessage({ type: "drag", value: true });
window.chrome.webview.postMessage({ type: "throttle", status: "menu" });

// trick for hiding "PRESS ESC TO EXIT POINTER LOCK" also breaks the default notification for downloads
const originalExportSettings = window.exportSettings;
window.exportSettings = () => {
	window.glorp.showNotification("Settings exported to Downloads!", false, 3);
	return originalExportSettings();
};

// disable cpu throttling while on the skins menu
// fixes it taking 10 years to load

const originalshowWindow = window.showWindow;
window.showWindow = (...args) => {
	const number = args[0];
	switch (number) {
		case 3:
		case 53:
			window.chrome.webview.postMessage({ type: "throttle", status: "game" });
			break;
		case 15:
		case 26:
		case 52:
		case 9:
		case 44:
		case 43:
		case 40:
		case 38:
		case 50:
		case 17:
		case 39:
		case 51:
		case 16:
		case 34:
			window.chrome.webview.postMessage({ type: "throttle", status: "menu" });
			break;
	}
	return originalshowWindow.apply(this, args);
};

const originalclosWind = window.closWind;
window.closWind = (...args) => {
	window.chrome.webview.postMessage({ type: "drag", value: true });
	window.chrome.webview.postMessage({ type: "throttle", status: "menu" });
	return originalclosWind.apply(this, args);
};

window.glorp.bindShoot = () => {
	window.changeCont("shoot", 1, undefined);
	const eventOptions = {
		key: "F20",
		code: "F20",
		keyCode: 131,
		which: 131,
		bubbles: true,
		cancelable: true,
	};
	window.dispatchEvent(new KeyboardEvent("keydown", eventOptions));
	window.dispatchEvent(new KeyboardEvent("keyup", eventOptions));
};
