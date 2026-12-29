(function () {
  const STORAGE_KEY = "crabspace-theme";
  const root = document.documentElement;

  // 1. Persisted theme (defaults to dark, respects saved choice)
  const saved = localStorage.getItem(STORAGE_KEY);
  if (saved === "light" || saved === "dark") {
    root.dataset.theme = saved;
  } else if (window.matchMedia && window.matchMedia("(prefers-color-scheme: light)").matches) {
    root.dataset.theme = "dark";
  }

  function updateThemeButton(btn) {
    if (!btn) return;
    btn.textContent = root.dataset.theme === "dark" ? "Light Mode" : "Dark Mode";
  }

  const themeBtn = document.getElementById("theme-toggle");
  updateThemeButton(themeBtn);
  if (themeBtn) {
    themeBtn.addEventListener("click", () => {
      const next = root.dataset.theme === "dark" ? "light" : "dark";
      root.dataset.theme = next;
      localStorage.setItem(STORAGE_KEY, next);
      updateThemeButton(themeBtn);
    });
  }

  // 2. Responsive mobile menu
  const menuBtn = document.getElementById("menu-toggle");
  const navLinks = document.getElementById("nav-links");
  if (menuBtn && navLinks) {
    menuBtn.addEventListener("click", () => {
      const isOpen = navLinks.classList.toggle("open");
      menuBtn.setAttribute("aria-expanded", String(isOpen));
    });
  }

  // 3. Copy-to-clipboard for code blocks
  document.querySelectorAll(".copy-btn").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const pre = btn.closest(".code-block")?.querySelector("pre");
      if (!pre) return;
      try {
        await navigator.clipboard.writeText(pre.innerText.trim());
        const original = btn.textContent;
        btn.textContent = "Copied";
        setTimeout(() => {
          btn.textContent = original;
        }, 1600);
      } catch {
        btn.textContent = "Select & Copy";
      }
    });
  });

  // 4. Platform tabs (Windows / Linux / macOS)
  document.querySelectorAll("[data-tab-group]").forEach((group) => {
    const buttons = group.querySelectorAll(".tab-btn");
    const panels = group.querySelectorAll(".tab-panel");
    buttons.forEach((btn) => {
      btn.addEventListener("click", () => {
        const target = btn.dataset.tab;
        buttons.forEach((b) => b.classList.toggle("active", b === btn));
        panels.forEach((p) => p.classList.toggle("active", p.dataset.panel === target));
      });
    });
  });

  // 5. OS auto-detection for direct download CTA
  const ua = navigator.userAgent.toLowerCase();
  const platform = (navigator.platform || "").toLowerCase();
  let detected = {
    id: "windows",
    label: "Download Windows Installer (.exe)",
    url: "https://github.com/MHAlberto/crabdisk/releases/download/v0.3.0/CrabSpace-0.3.0-windows-x86_64-setup.exe",
    note: "Detected Windows · Full per-user installer (Start Menu, Desktop & Explorer context menu) — no admin required."
  };

  if (ua.includes("mac") || platform.includes("mac")) {
    detected = {
      id: "macos-arm64",
      label: "Download macOS Universal (.dmg)",
      url: "https://github.com/MHAlberto/crabdisk/releases/download/v0.3.0/CrabSpace-0.3.0-macos-universal.dmg",
      note: "Detected macOS · Universal Disk Image (Apple Silicon + Intel) — drag CrabSpace.app to Applications."
    };
  } else if (ua.includes("linux") && !ua.includes("android")) {
    detected = {
      id: "linux",
      label: "Download Linux Package (.deb)",
      url: "https://github.com/MHAlberto/crabdisk/releases/download/v0.3.0/CrabSpace-0.3.0-linux-x86_64.deb",
      note: "Detected Linux · Debian/Ubuntu .deb package with desktop icon & launcher (portable tar.gz also available)."
    };
  }

  const heroDl = document.getElementById("auto-download-btn");
  const heroHint = document.getElementById("auto-download-hint");
  if (heroDl) {
    heroDl.href = detected.url;
    heroDl.textContent = detected.label;
  }
  if (heroHint) {
    heroHint.textContent = detected.note;
  }

  const dlCard = document.querySelector(`[data-os-card="${detected.id}"]`);
  if (dlCard) {
    dlCard.classList.add("panel-highlight");
    const badge = dlCard.querySelector(".os-rec-badge");
    if (badge) badge.style.display = "inline-block";
  }

  // 6. Interactive Storage Category Inspector demo (features.html)
  const demoRoot = document.getElementById("storage-demo");
  if (demoRoot) {
    const categories = [
      {
        id: "dev",
        name: "Development",
        size: "118.4 GB",
        pct: 30,
        color: "#7ba4db",
        advice: "High recovery potential: Rust target/ folders, node_modules, and .venv build caches can be regenerated safely.",
        examples: ["target/debug/ (38.2 GB)", "node_modules/ (29.6 GB)", ".cargo/registry (14.1 GB)"]
      },
      {
        id: "apps",
        name: "Applications",
        size: "84.2 GB",
        pct: 21,
        color: "#a78bfa",
        advice: "Use official OS uninstallers via the Applications view rather than deleting program folders manually.",
        examples: ["Program Files / /Applications (68.0 GB)", "AppData / Library binaries (16.2 GB)"]
      },
      {
        id: "other",
        name: "Other",
        size: "72.6 GB",
        pct: 18,
        color: "#d9a152",
        advice: "Click 'Other' in CrabSpace to inspect what's inside! VHDX virtual disks are flagged as Review Only, while old .iso/.zip installers can be trashed.",
        examples: ["docker_data.vhdx (42.8 GB — Keep / Compact)", "ubuntu-24.04.iso (5.9 GB — Safe to Trash)", "backup-2025.zip (12.4 GB — Review)"]
      },
      {
        id: "media",
        name: "Videos & Images",
        size: "54.0 GB",
        pct: 14,
        color: "#58b8b0",
        advice: "Run 5-Phase BLAKE3 Duplicate Detection to find identical media copies while preserving the oldest original.",
        examples: ["RAW photos (26.4 GB)", "Screen recordings .mp4 (27.6 GB)"]
      },
      {
        id: "caches",
        name: "Caches & Temp",
        size: "36.8 GB",
        pct: 9,
        color: "#e8622b",
        advice: "Low-Risk cleanup candidates: browser caches, shader caches, crash dumps, and temp directories.",
        examples: ["Browser GPU/Code Cache (14.2 GB)", "App Temp & Logs (22.6 GB)"]
      },
      {
        id: "system",
        name: "System & Unaccounted",
        size: "31.0 GB",
        pct: 8,
        color: "#6b7280",
        advice: "Protected OS files and transparent OS-vs-scanned delta (permissions, snapshots, filesystem metadata). Never auto-cleaned.",
        examples: ["OS System Files (24.7 GB)", "Unaccounted OS delta (6.3 GB)"]
      }
    ];

    const bar = demoRoot.querySelector(".storage-bar");
    const legend = demoRoot.querySelector(".demo-legend");
    const titleEl = demoRoot.querySelector("#demo-cat-title");
    const adviceEl = demoRoot.querySelector("#demo-cat-advice");
    const examplesEl = demoRoot.querySelector("#demo-cat-examples");

    function selectCategory(id) {
      const cat = categories.find((c) => c.id === id) || categories[0];
      bar.querySelectorAll(".storage-seg").forEach((el) => {
        el.classList.toggle("active", el.dataset.id === cat.id);
      });
      legend.querySelectorAll(".legend-pill").forEach((el) => {
        el.classList.toggle("active", el.dataset.id === cat.id);
      });
      titleEl.textContent = `${cat.name} — ${cat.size} (${cat.pct}%)`;
      adviceEl.textContent = cat.advice;
      examplesEl.innerHTML = cat.examples.map((ex) => `<li><code>${ex}</code></li>`).join("");
    }

    categories.forEach((cat) => {
      const seg = document.createElement("button");
      seg.type = "button";
      seg.className = "storage-seg";
      seg.dataset.id = cat.id;
      seg.style.width = `${cat.pct}%`;
      seg.style.background = cat.color;
      seg.title = `${cat.name}: ${cat.size} (${cat.pct}%)`;
      seg.addEventListener("click", () => selectCategory(cat.id));
      bar.appendChild(seg);

      const pill = document.createElement("button");
      pill.type = "button";
      pill.className = "legend-pill";
      pill.dataset.id = cat.id;
      pill.innerHTML = `<span class="legend-dot" style="background:${cat.color}"></span><span>${cat.name}</span><span class="tabular" style="color:var(--muted)">${cat.size}</span>`;
      pill.addEventListener("click", () => selectCategory(cat.id));
      legend.appendChild(pill);
    });

    selectCategory("other");
  }
})();
