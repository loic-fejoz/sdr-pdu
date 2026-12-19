const versionSelect = document.getElementById("version-select");
const boardRow = document.getElementById("board-row");
const boardSelect = document.getElementById("board-select");
const variantRow = document.getElementById("variant-row");
const variantSelect = document.getElementById("variant-select");
const buildSummary = document.getElementById("build-summary");
const versionMeta = document.getElementById("version-meta");
const antennaWarn = document.getElementById("antenna-warn");
const flashStatus = document.getElementById("flash-status");
const installButton = document.getElementById("install-button");
const installCta = document.getElementById("install-cta");

let activeBoards = [];
let activeBoard = null;
let activeVariants = [];

function showStatus(message, isWarn = false) {
  flashStatus.textContent = message;
  flashStatus.classList.toggle("notice-warn", isWarn);
  flashStatus.hidden = false;
}

function hideSelectionControls() {
  boardRow.hidden = true;
  variantRow.hidden = true;
  buildSummary.hidden = true;
  antennaWarn.hidden = true;
  installButton.hidden = true;
  versionMeta.textContent = "";
}

function renderMeta(entry) {
  versionMeta.textContent = "";

  const parts = [];
  if (entry.published_at) {
    parts.push(`Published: ${entry.published_at.slice(0, 10)}`);
  }

  if (parts.length > 0) {
    versionMeta.appendChild(document.createTextNode(parts.join(" · ")));
  }

  if (typeof entry.html_url === "string" && entry.html_url.startsWith("https://")) {
    if (parts.length > 0) {
      versionMeta.appendChild(document.createTextNode(" · "));
    }
    const link = document.createElement("a");
    link.href = entry.html_url;
    link.textContent = "Release notes";
    versionMeta.appendChild(link);
  }
}

function selectVariant(board, variant) {
  installButton.setAttribute("manifest", variant.manifest);
  installCta.textContent = `Connect & Flash ${board.chip}`;
  buildSummary.textContent = variant.summary || "";
  buildSummary.hidden = !variant.summary;
  antennaWarn.hidden = variant.band !== "5g";
  installButton.hidden = false;
}

function selectBoard(board, preferredVariantId = null) {
  activeBoard = board;
  const variants = Array.isArray(board.variants) ? board.variants : [];
  activeVariants = variants;
  variantSelect.textContent = "";

  if (variants.length === 0) {
    variantRow.hidden = true;
    buildSummary.hidden = true;
    antennaWarn.hidden = true;
    installButton.hidden = true;
    return;
  }

  let selectedIdx = 0;
  if (preferredVariantId) {
    const match = variants.findIndex((v) => v.id === preferredVariantId);
    if (match >= 0) {
      selectedIdx = match;
    }
  }

  if (variants.length > 1) {
    variants.forEach((variant, index) => {
      const option = document.createElement("option");
      option.value = String(index);
      option.textContent = variant.label;
      variantSelect.appendChild(option);
    });
    variantSelect.value = String(selectedIdx);
    variantRow.hidden = false;
  } else {
    variantRow.hidden = true;
  }

  selectVariant(board, variants[selectedIdx]);
}

function selectVersion(entry) {
  const prevBoardId = activeBoard ? activeBoard.id : null;
  const prevVariantIdx = Number(variantSelect.value);
  const prevVariantId =
    activeVariants[prevVariantIdx] ? activeVariants[prevVariantIdx].id : null;

  const boards = Array.isArray(entry.boards) ? entry.boards : [];
  activeBoards = boards;
  boardSelect.textContent = "";
  renderMeta(entry);

  if (boards.length === 0) {
    hideSelectionControls();
    showStatus("No firmware images found for this release.", true);
    return;
  }

  flashStatus.hidden = true;
  let selectedIdx = 0;
  if (prevBoardId) {
    const match = boards.findIndex((b) => b.id === prevBoardId);
    if (match >= 0) {
      selectedIdx = match;
    }
  }

  boards.forEach((board, index) => {
    const option = document.createElement("option");
    option.value = String(index);
    option.textContent = board.label;
    boardSelect.appendChild(option);
  });
  boardSelect.value = String(selectedIdx);
  boardRow.hidden = false;

  const chosenBoard = boards[selectedIdx];
  const preserveVariantId = chosenBoard.id === prevBoardId ? prevVariantId : null;
  selectBoard(chosenBoard, preserveVariantId);
}

async function init() {
  try {
    const response = await fetch("./firmware/versions.json", { cache: "no-store" });
    if (!response.ok) {
      throw new Error(`HTTP ${response.status}`);
    }

    const data = await response.json();
    const versions = Array.isArray(data.versions) ? data.versions : [];

    versionSelect.textContent = "";

    if (versions.length === 0) {
      const option = document.createElement("option");
      option.textContent = "No releases available";
      versionSelect.appendChild(option);
      versionSelect.disabled = true;
      hideSelectionControls();
      showStatus("No tagged firmware release (v*) has been published yet.");
      return;
    }

    versions.forEach((entry, index) => {
      const option = document.createElement("option");
      option.value = String(index);
      option.textContent = index === 0 ? `${entry.tag} (latest)` : entry.tag;
      versionSelect.appendChild(option);
    });

    versionSelect.disabled = false;
    selectVersion(versions[0]);

    versionSelect.addEventListener("change", () => {
      const idx = Number(versionSelect.value);
      const chosen = versions[idx];
      if (chosen) {
        selectVersion(chosen);
      }
    });

    boardSelect.addEventListener("change", () => {
      const idx = Number(boardSelect.value);
      const chosen = activeBoards[idx];
      if (chosen) {
        selectBoard(chosen);
      }
    });

    variantSelect.addEventListener("change", () => {
      const idx = Number(variantSelect.value);
      const chosen = activeVariants[idx];
      if (activeBoard && chosen) {
        selectVariant(activeBoard, chosen);
      }
    });
  } catch (err) {
    versionSelect.textContent = "";
    const option = document.createElement("option");
    option.textContent = "Unavailable";
    versionSelect.appendChild(option);
    versionSelect.disabled = true;
    hideSelectionControls();
    showStatus(`Unable to load firmware list (${err.message}).`, true);
  }
}

init();
