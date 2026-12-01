class AccountManager {
	constructor() {
		this.button = document.createElement("div");
		this.button.textContent = "Accounts";
		this.button.classList.add("button", "buttonB", "bigShadowT");
		this.button.style.cssText =
			"display: block; padding-top: 7px; padding-bottom: 22px; margin-top: 7px; height: 21px; line-height: 35px; width: 162px; font-size: 20px !important; margin-left: 3px;";

		this.container = document.createElement("div");
		this.accounts = JSON.parse(localStorage.getItem("accounts") || "[]");
		this.cancelCompListener = null;

		window.glorp.settings.toggleAccountManager = (enabled) => this.toggle(enabled);

		this.toggle(true);
	}

	toggle(enabled) {
		this.cancelCompListener?.();
		this.cancelCompListener = null;

		if (enabled) {
			document.querySelector("#signedOutHeaderBar")?.append(this.button);
			this.button.addEventListener("click", this.createMenu);
			this.cancelCompListener = onCompGameReady(() => {
				this.button.style.cssText =
					"display: block; padding: 14px 24px 22px; bottom: 0; right: 0; z-index: 9; font-size: 21px !important; position: absolute;";
				document.querySelector("#compBtnLst")?.append(this.button);
			});
		} else {
			this.button.removeEventListener("click", this.createMenu);
			this.button.remove();
		}
	}

	handleMenuClick = (event) => {
		const clickedElement = event.target;
		if (clickedElement.classList.contains("accountHolder")) {
			this.handleAccountSelection(clickedElement);
		} else {
			switch (clickedElement.id) {
				case "newAccountButton":
					this.switchTabs();
					break;
				case "createAccountButton":
					this.createNewAccount();
					break;
				case "accountMenu":
				case "windowHolder":
				case "accountContainer":
					this.removeWindow();
					break;
			}
		}
	};

	encode(decoded) {
		const key = decoded.length;
		const encoded = decoded
			.split("")
			.map((char) => String.fromCharCode(char.charCodeAt(0) + key))
			.join("");
		return encodeURIComponent(encoded);
	}

	createNewAccount() {
		const usernameInput = document.querySelector("#username");
		const passwordInput = document.querySelector("#password");
		const colorInput = document.querySelector("#color-picker");
		if (!usernameInput || !passwordInput || !colorInput) return;

		let username = usernameInput.value;
		let password = passwordInput.value;
		const color = colorInput.value;

		if (!username.trim() || !password.trim()) {
			this.switchTabs();
			return;
		}
		if (this.accounts.some((account) => this.decode(account.username) === username)) return;

		username = this.encode(username);
		password = this.encode(password);

		this.accounts.push({ username, password, color });
		localStorage.setItem("accounts", JSON.stringify(this.accounts));
		this.resetForm();
		this.updateAccounts();
		this.switchTabs();
	}

	decode(encoded) {
		const username = decodeURIComponent(encoded);
		const key = username.length;
		return username
			.split("")
			.map((char) => String.fromCharCode(char.charCodeAt(0) - key))
			.join("");
	}

	handleAccountSelection(element) {
		const account = this.accounts.find((acc) => this.decode(acc.username) === element.textContent);
		if (!account) return;

		this.removeWindow();
		window.loginOrRegister();

		queueMicrotask(() => {
			const toggleBtn = document.querySelector(".auth-toggle-btn");
			if (toggleBtn?.textContent.includes("username")) toggleBtn.click();

			queueMicrotask(() => {
				const nameInput = document.querySelector("#accName");
				const passInput = document.querySelector("#accPass");
				if (!nameInput || !passInput) return;
				nameInput.value = this.decode(account.username);
				passInput.value = this.decode(account.password);
				// send input otherwise it thinks its empty
				nameInput.dispatchEvent(new Event("input", { bubbles: true }));
				passInput.dispatchEvent(new Event("input", { bubbles: true }));
				document.querySelector(".io-button")?.click();
			});
		});
	}

	resetForm() {
		const colorPicker = document.querySelector("#color-picker");
		if (colorPicker) {
			colorPicker.value = `#${Math.floor(Math.random() * 16777215)
				.toString(16)
				.padStart(6, "0")}`;
		}
		const username = document.querySelector("#username");
		if (username) username.value = "";
		const password = document.querySelector("#password");
		if (password) password.value = "";
	}

	switchTabs() {
		document.querySelector("#accountContainerTab")?.classList.toggle("hidden");
		document.querySelector("#accountCreatorTab")?.classList.toggle("hidden");
	}

	updateAccounts() {
		const accountContainer = document.querySelector("#accountContainer");
		if (!accountContainer) return;

		const nodes = this.accounts.map((account) => {
			const accountHolder = document.createElement("div");
			accountHolder.classList.add("accountHolder");
			accountHolder.style.color = account.color;
			accountHolder.textContent = this.decode(account.username);
			return accountHolder;
		});
		accountContainer.replaceChildren(...nodes);
	}

	removeWindow() {
		this.container.removeEventListener("contextmenu", this.removeAccount);
		document.removeEventListener("click", this.handleMenuClick);
		this.container.remove();
	}

	createMenu = () => {
		import("../components/accountManager.html").then((html) => {
			this.removeWindow();
			this.container.innerHTML = html.default;
			document.body.append(this.container);
			this.updateAccounts();
			this.container.addEventListener("contextmenu", this.removeAccount);
			document.addEventListener("click", this.handleMenuClick);
			this.resetForm();
		});
	};

	removeAccount = (event) => {
		event.preventDefault();
		const clickedElement = event.target;
		if (clickedElement.classList.contains("accountHolder")) {
			const index = this.accounts.findIndex((account) => this.decode(account.username) === clickedElement.textContent);
			if (index > -1) {
				this.accounts.splice(index, 1);
				localStorage.setItem("accounts", JSON.stringify(this.accounts));
				this.updateAccounts();
			}
		}
	};
}

new AccountManager();
