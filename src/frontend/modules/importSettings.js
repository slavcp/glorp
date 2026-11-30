const setHolder = document.createElement("div");
setHolder.classList = "settName";

const settings = {
	Keybinds: localStorage.getItem("glorp_Keybinds") === "true" || localStorage.getItem("glorp_Keybinds") === null,
	Sensitivity:
		localStorage.getItem("glorp_Sensitivity") === "true" || localStorage.getItem("glorp_Sensitivity") === null,
	Sound: localStorage.getItem("glorp_Sound") === "true" || localStorage.getItem("glorp_Sound") === null,
};

let html = "";
for (const setting in settings) {
	html += `
	Import ${setting}
<label class="switch">
		<input type="checkbox" onclick="window.localStorage.setItem('glorp_${setting}', this.checked)" ${settings[setting] ? "checked" : ""}>
			<span class="slider">
				<span class="grooves">
				</span>
				</span>
	</label>
	<br>`;
}

setHolder.innerHTML = html;

hook(window, "importSettingsPopup", function (args, original) {
	const result = original.apply(this, args);
	queueMicrotask(() => {
		const importTxtElement = document.querySelector("#importTxt");
		importTxtElement?.parentNode?.insertBefore(setHolder, importTxtElement.nextSibling);
	});
	return result;
});

hook(window, "importSettings", function (args, original) {
	const importTxtElement = document.querySelector("#importTxt");
	if (importTxtElement) {
		try {
			const json = JSON.parse(importTxtElement.value);

			// settings fallback to defaults for everything besides controls
			// just keep them
			if (localStorage.getItem("glorp_Sensitivity") === "false") {
				json.sensitivityX = localStorage.getItem("kro_setngss_sensitivityX");
				json.sensitivityY = localStorage.getItem("kro_setngss_sensitivityY");
				json.aimSensitivityX = localStorage.getItem("kro_setngss_aimSensitivityX");
				json.aimSensitivityY = localStorage.getItem("kro_setngss_aimSensitivityY");
			}

			if (localStorage.getItem("glorp_Sound") === "false") {
				json.sound = localStorage.getItem("kro_setngss_sound");
				json.ambientVolume = localStorage.getItem("kro_setngss_ambientVolume");
				json.dialogueVolume = localStorage.getItem("kro_setngss_dialogueVolume");
				json.micVolume = localStorage.getItem("kro_setngss_micVolume");
				json.voiceVolume = localStorage.getItem("kro_setngss_voiceVolume");
				json.voiceDistance = localStorage.getItem("kro_setngss_voiceDistance");
				json.gunsVolume = localStorage.getItem("kro_setngss_gunsVolume");
				json.playerVolume = localStorage.getItem("kro_setngss_playerVolume");
				json.skinVolume = localStorage.getItem("kro_setngss_skinVolume");
				json.uiVolume = localStorage.getItem("kro_setngss_uiVolume");
				json.assetVolume = localStorage.getItem("kro_setngss_assetVolume");
			}

			if (localStorage.getItem("glorp_Keybinds") === "false") delete json.controls;

			importTxtElement.value = JSON.stringify(json);
		} catch {
			/* ignore invalid JSON and let game handler report it */
		}
	}

	const result = original.apply(this, args);
	window.glorp?.bindShoot?.();
	return result;
});
