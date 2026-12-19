const versionSelect = document.getElementById("version-select");
const variantRow = document.getElementById("variant-row");
const variantSelect = document.getElementById("variant-select");
const versionMeta = document.getElementById("version-meta");
const flashStatus = document.getElementById("flash-status");
const installButton = document.getElementById("install-button");

let activeVariants = [];

function showStatus(message, isWarn = false) {
  flashStatus.textContent = message;
  flashStatus.classList.toggle("notice-warn", isWarn);
  flashStatus.hidden = false;
}

function renderMeta(entry) {
  versionMeta.textContent = "";

  const parts = [];
  if (entry.published_at) {
    parts.push(`Published: ${entry.published_at.slice(0, 10)}`);
  }
  if (Array.isArray(entry.chips) && entry.chips.length > 0) {
    parts.push(`Chips: ${entry.chips.join(", ")}`);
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

function selectVersion(entry) {
  const variants = Array.isArray(entry.variants) ? entry.variants : [];
  activeVariants = variants;
  variantSelect.textContent = "";

  if (variants.length > 0) {
    variants.forEach((variant, index) => {
      const option = document.createElement("option");
      option.value = String(index);
      option.textContent = variant.label;
      variantSelect.appendChild(option);
    });
    variantRow.hidden = false;
    installButton.setAttribute("manifest", variants[0].manifest);
  } else {
    variantRow.hidden = true;
    installButton.setAttribute("manifest", entry.manifest);
  }

  installButton.hidden = false;
  renderMeta(entry);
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
      variantRow.hidden = true;
      installButton.hidden = true;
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

    variantSelect.addEventListener("change", () => {
      const idx = Number(variantSelect.value);
      const chosen = activeVariants[idx];
      if (chosen) {
        installButton.setAttribute("manifest", chosen.manifest);
      }
    });
  } catch (err) {
    versionSelect.textContent = "";
    const option = document.createElement("option");
    option.textContent = "Unavailable";
    versionSelect.appendChild(option);
    versionSelect.disabled = true;
    variantRow.hidden = true;
    installButton.hidden = true;
    showStatus(`Unable to load firmware list (${err.message}).`, true);
  }
}

init();
