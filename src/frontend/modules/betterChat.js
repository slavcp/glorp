class BetterChat {
	constructor() {
		this.teamModes = new Set([
			"Team Deathmatch",
			"Hardpoint",
			"Capture the Flag",
			"Hide & Seek",
			"Infected",
			"Last Man Standing",
			"Simon Says",
			"Prop Hunt",
			"Boss Hunt",
			"Deposit",
			"Stalker",
			"Kill Confirmed",
			"Defuse",
			"Traitor",
			"Blitz",
			"Domination",
			"Squad Deathmatch",
			"Team Defender",
		]);

		window.glorp.settings.toggleBetterChat = (enabled) => this.toggle(enabled);
		this.initDom();
		this.observer = new MutationObserver((mutations) => this.parseMessages(mutations));
		this.toggle(true);
	}

	initDom() {
		this.chatHolder = document.querySelector("#chatHolder");
		this.chatList = document.querySelector("#chatList");
		this.chatInput = document.querySelector("#chatInput");
		this.chatSwitch = document.querySelector("#chatSwitch");
		this.channelT = document.createElement("div");
		this.channelA = document.createElement("div");
		this.channelT.style.cssText = "float: left; display: inline-block; margin-right: 5px; color: #9eeb56;";
		this.channelT.textContent = "[T]";
		this.channelA.style.cssText = "float: left; display: inline-block; margin-right: 5px; color: #eb5656;";
		this.channelA.textContent = "[M]";
	}

	switchChat = (event) => {
		if (event.key !== "Tab") return;
		window.switchChat(this.chatSwitch);
		event.preventDefault();
	};

	clearChat = () => {
		this.chatInput.value = "";
		this.chatInput.blur();
	};

	parseMessages(mutations) {
		let isTeamMode;
		let shouldScroll = false;

		for (const mutation of mutations) {
			for (const node of mutation.addedNodes) {
				// text nodes have no querySelector, and a throw here aborts the whole mutation batch
				if (!(node instanceof Element)) continue;
				const chatItem = node.querySelector(".chatItem");
				if (!chatItem) continue;
				const chatMsg = chatItem.querySelector(".chatMsg");
				if (!chatMsg) continue;
				if (chatMsg.textContent.includes("Text & Voice Chat")) {
					node.remove();
					continue;
				}
				if (!chatItem.textContent.includes("\u200E:") || !node.dataset.tab) continue;
				if (isTeamMode === undefined) isTeamMode = this.teamModes.has(window.getGameActivity().mode);
				if (!isTeamMode) continue;

				if (node.dataset.tab === "0") {
					const clone = this.channelA.cloneNode(true);
					chatMsg.insertBefore(clone, chatMsg.firstChild);
				} else if (node.dataset.tab === "1") {
					const clone = this.channelT.cloneNode(true);
					chatMsg.insertBefore(clone, chatMsg.firstChild);
				}
				shouldScroll = true;
			}
		}

		if (shouldScroll) {
			this.chatList.scrollTop = this.chatList.scrollHeight;
		}
	}

	toggle(enabled) {
		setStyle("glorp_betterChatCSS", () => import("../components/betterChat.css"), enabled);
		if (enabled) {
			this.chatInput.addEventListener("keydown", this.switchChat, { capture: true });
			this.chatInput.addEventListener("blur", this.clearChat);
			this.observer.observe(this.chatList, { childList: true });
		} else {
			this.chatInput.removeEventListener("keydown", this.switchChat, { capture: true });
			this.chatInput.removeEventListener("blur", this.clearChat);
			this.observer.disconnect();
		}
	}
}

new BetterChat();
