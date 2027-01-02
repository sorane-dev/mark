/* Strict-CSP compliant slide deck controller (zero inline scripts/styles) */
(() => {
  const slides = Array.from(document.querySelectorAll(".slide"));
  if (slides.length === 0) return;

  const btnPrev = document.getElementById("btn-prev");
  const btnNext = document.getElementById("btn-next");
  const btnOverview = document.getElementById("btn-overview");
  const btnPrint = document.getElementById("btn-print");
  const btnFullscreen = document.getElementById("btn-fullscreen");
  const counterEl = document.getElementById("deck-counter");
  const progressEl = document.getElementById("deck-progress");

  const overviewLabel = btnOverview?.dataset.labelOverview || "Grid (G)";
  const slideLabel = btnOverview?.dataset.labelSlide || "Slide view";

  let current = 0;
  let overview = false;

  function parseHash() {
    const m = window.location.hash.match(/^#slide-(\d+)$/);
    if (!m) return 0;
    const idx = parseInt(m[1], 10) - 1;
    if (Number.isNaN(idx)) return 0;
    return Math.max(0, Math.min(slides.length - 1, idx));
  }

  function render(updateHash = true) {
    slides.forEach((el, idx) => {
      el.classList.toggle("is-active", idx === current);
      el.setAttribute("aria-hidden", overview || idx === current ? "false" : "true");
    });
    if (counterEl) {
      counterEl.textContent = `${current + 1} / ${slides.length}`;
    }
    if (btnPrev) btnPrev.disabled = current === 0;
    if (btnNext) btnNext.disabled = current === slides.length - 1;
    if (btnOverview) {
      btnOverview.setAttribute("aria-pressed", overview ? "true" : "false");
      btnOverview.textContent = overview ? slideLabel : overviewLabel;
    }
    if (progressEl) {
      progressEl.value = current + 1;
      progressEl.max = slides.length;
    }
    document.body.classList.toggle("is-overview", overview);
    if (updateHash) {
      const target = `#slide-${current + 1}`;
      if (window.location.hash !== target) {
        window.history.replaceState(null, "", target);
      }
    }
  }

  function goTo(idx) {
    current = Math.max(0, Math.min(slides.length - 1, idx));
    overview = false;
    render(true);
    window.scrollTo({ top: 0, behavior: "instant" });
  }

  function toggleOverview() {
    overview = !overview;
    render(false);
    if (overview) {
      slides[current].scrollIntoView({ block: "center" });
    } else {
      window.scrollTo({ top: 0, behavior: "instant" });
    }
  }

  document.body.classList.add("is-interactive");
  current = parseHash();
  render(false);

  if (btnPrev) btnPrev.addEventListener("click", () => goTo(current - 1));
  if (btnNext) btnNext.addEventListener("click", () => goTo(current + 1));
  if (btnOverview) btnOverview.addEventListener("click", toggleOverview);
  if (btnPrint) btnPrint.addEventListener("click", () => window.print());
  if (btnFullscreen) {
    btnFullscreen.addEventListener("click", () => {
      if (!document.fullscreenElement) {
        document.documentElement.requestFullscreen?.().catch(() => {});
      } else {
        document.exitFullscreen?.().catch(() => {});
      }
    });
  }

  slides.forEach((slide, idx) => {
    slide.addEventListener("click", () => {
      if (overview) goTo(idx);
    });
  });

  window.addEventListener("hashchange", () => {
    current = parseHash();
    render(false);
  });

  window.addEventListener("keydown", (ev) => {
    if (ev.metaKey || ev.ctrlKey || ev.altKey) return;
    const tag = ev.target?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    switch (ev.key) {
      case "ArrowRight":
      case "PageDown":
      case " ":
      case "j":
        if (!overview) {
          ev.preventDefault();
          goTo(current + 1);
        }
        break;
      case "ArrowLeft":
      case "PageUp":
      case "Backspace":
      case "k":
        if (!overview) {
          ev.preventDefault();
          goTo(current - 1);
        }
        break;
      case "Home":
        ev.preventDefault();
        goTo(0);
        break;
      case "End":
        ev.preventDefault();
        goTo(slides.length - 1);
        break;
      case "g":
      case "G":
      case "Escape":
        if (ev.key === "Escape" && !overview) return;
        ev.preventDefault();
        toggleOverview();
        break;
      case "f":
      case "F":
        ev.preventDefault();
        btnFullscreen?.click();
        break;
      default:
        break;
    }
  });

  let touchStartX = null;
  window.addEventListener(
    "touchstart",
    (ev) => {
      if (ev.changedTouches.length === 1) touchStartX = ev.changedTouches[0].clientX;
    },
    { passive: true },
  );
  window.addEventListener(
    "touchend",
    (ev) => {
      if (touchStartX === null || overview || ev.changedTouches.length !== 1) return;
      const dx = ev.changedTouches[0].clientX - touchStartX;
      touchStartX = null;
      if (Math.abs(dx) > 48) {
        goTo(dx < 0 ? current + 1 : current - 1);
      }
    },
    { passive: true },
  );
})();
