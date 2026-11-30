class Notification {
	constructor(message, reqUserInput, duration) {
		this.message = message;
		this.reqUserInput = reqUserInput;
		this.duration = duration;
		this.closed = false;
		if (reqUserInput) {
			this.promise = new Promise((resolve) => {
				this.resolvePromise = resolve;
			});
		}
		this.show();
	}

	async createNotificationElement() {
		this.notificationEl = document.createElement("div");
		this.notificationEl.className = "glorp-notification";
		const notificationHtml = await import("./components/notification.html");
		this.notificationEl.innerHTML = notificationHtml.default;

		this.notificationEl.querySelector(".notification-content").textContent = this.message;
		this.timerEl = this.notificationEl.querySelector(".notification-timer");
		this.timerEl.textContent = this.duration;
		if (this.reqUserInput) this.notificationEl.querySelector(".notification-actions").style.display = "block";

		document.body.append(this.notificationEl);
	}

	startTimer() {
		this.countdown = setInterval(() => {
			this.duration--;
			if (this.timerEl) this.timerEl.textContent = this.duration;
			if (this.duration <= 0) {
				clearInterval(this.countdown);
				if (this.resolvePromise) this.resolvePromise(false);
				this.hide();
			}
		}, 1000);
	}

	hide() {
		if (this.closed) return;
		this.closed = true;
		clearInterval(this.countdown);
		if (this.handlePromise) document.removeEventListener("keydown", this.handlePromise);
		if (!this.notificationEl) return;
		this.notificationEl.classList.add("slide-out");
		setTimeout(() => this.notificationEl?.remove(), 2000);
	}

	async show() {
		await this.createNotificationElement();
		setTimeout(() => this.notificationEl?.classList.add("slide-in"), 10);
		this.startTimer();

		if (this.reqUserInput) {
			this.handlePromise = (event) => {
				if (event.key === "y" || event.key === "n") {
					const action = event.key === "y";

					this.notificationEl?.querySelector(`[data-key="${event.key}"]`)?.classList.add("bounce");

					this.resolvePromise(action);
					this.hide();
				}
			};
			document.addEventListener("keydown", this.handlePromise);
		}
	}
}

window.glorp.showNotification = (message, reqUserInput, seconds) => {
	const notification = new Notification(message, reqUserInput, seconds);
	if (reqUserInput) return notification.promise;

	return notification;
};
