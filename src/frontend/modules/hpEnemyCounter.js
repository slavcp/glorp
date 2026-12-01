class HpEnemyCounter {
	constructor() {
		this.numberDisplay = document.createElement("div");
		this.numberDisplay.id = "hpEnemyCounter";
		this.numberDisplay.classList.add("statIcon");
		this.numberDisplay.style.cssText = "display: inline-block; transform: translate(0, -2.7px);";
		this.numberDisplay.innerHTML = `
            <div class="greyInner" style="display: flex">
                <span style="color:white; font-size:15px; margin-right: 4px;">on</span>
                <span id="myScoreVal" class="pointVal">0</span>
            </div>`;

		this.enemyOBJ = 0;
		this.enemyTimeout = null;
		this.observer = null;
		this.pointCounter = null;
		this.teamScores = null;
		this.cancelCompListener = null;
		window.glorp.settings.toggleHpEnemyCounter = (enabled) => this.toggle(enabled);
		this.toggle(true);
	}
	toggle(enabled) {
		this.cancelCompListener?.();
		this.cancelCompListener = null;

		if (enabled) {
			this.cancelCompListener = onCompGameReady(() => this.setupDisplay());
		} else {
			this.observer?.disconnect();
			this.teamScores = null;
			this.numberDisplay.remove();
		}
	}

	processTeamScores = () => {
		for (const team of (this.teamScores ?? document).querySelectorAll("#tScoreC1, #tScoreC2")) {
			if (team && !team.className.includes("you")) {
				const scoreText = team.nextElementSibling?.textContent;
				const currentEnemyOBJ = Number.parseInt(scoreText, 10);
				if (Number.isNaN(currentEnemyOBJ)) continue;

				if (currentEnemyOBJ > this.enemyOBJ && this.pointCounter) {
					this.pointCounter.textContent = (currentEnemyOBJ - this.enemyOBJ) / 10;
					if (this.enemyTimeout) clearTimeout(this.enemyTimeout);
					this.enemyTimeout = setTimeout(() => {
						if (this.pointCounter) this.pointCounter.textContent = "0";
						this.enemyTimeout = null;
					}, 1600);
				}
				this.enemyOBJ = currentEnemyOBJ;
			}
		}
	};

	setupDisplay() {
		this.pointCounter = this.numberDisplay.querySelector(".pointVal");
		document.querySelector(".topRightCounters")?.append(this.numberDisplay);

		// re-enabling must not stack a second observer
		this.observer?.disconnect();
		const teamScores = document.querySelector("#teamScores");
		this.teamScores = teamScores;
		if (!teamScores) return;
		this.observer = new MutationObserver(this.processTeamScores);
		this.observer.observe(teamScores, {
			childList: true,
			subtree: true,
		});
	}
}

new HpEnemyCounter();
