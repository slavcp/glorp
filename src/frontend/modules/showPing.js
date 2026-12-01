class ShowPing {
	constructor() {
		this.win = window.windows?.[22];
		if (!this.win?.genList) return;
		this.originalGenList = this.win.genList;
		this.parser = new DOMParser();

		window.glorp.settings.toggleShowPing = (enabled) => this.toggle(enabled);

		this.toggle(true);
	}

	toggle(enabled) {
		if (!this.win) return;
		if (enabled) this.win.genList = (...args) => this.modifiedGenList(...args);
		else this.win.genList = this.originalGenList;
	}

	modifiedGenList(...args) {
		const htmlString = this.originalGenList.apply(this.win, args);

		const doc = this.parser.parseFromString(htmlString, "text/html");
		const pingIcons = doc.querySelectorAll(".pListPing.material-icons");

		for (const icon of pingIcons) {
			const pingValue = icon.getAttribute("title");

			icon.classList.remove("pListPing", "material-icons");
			icon.removeAttribute("title");

			icon.textContent = `${pingValue || "N/A"} `;
		}
		return doc.body.innerHTML;
	}
}

new ShowPing();
