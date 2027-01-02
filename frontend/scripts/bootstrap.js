const { listen, emit } = window.__TAURI__.event;

window.charts = {};

function createChart(graphId) {
  const chart = document.getElementById(graphId);
  if (!chart || typeof Chart !== "function") return;

  const ctx = chart.getContext("2d");
  if (!ctx) return;

  const style = window.getComputedStyle(chart);
  const ink = style.getPropertyValue("--color-text-primary").trim();
  const guide = style.getPropertyValue("--color-border-strong").trim();
  if (!ink || !guide) return;

  return new Chart(ctx, {
    type: "line",
    data: {
      labels: [],
      datasets: [
        {
          data: [],
          borderColor: ink,
          borderWidth: 2,
          fill: false,
          // Cubic smoothing invents extrema between identical readings.
          tension: 0,
          spanGaps: false,
        },
      ],
    },
    options: {
      animation: false,
      responsive: true,
      maintainAspectRatio: false,
      plugins: {
        legend: {
          display: false,
        },
        title: {
          display: false,
        },
      },
      scales: {
        x: {
          grid: { color: guide },
          border: { color: guide },
          ticks: {
            color: ink,
            font: {
              family: "Montserrat, Arial, sans-serif",
              size: 12,
              weight: "normal",
            },
          },
          title: {
            display: true,
            text: "",
            color: ink,
            font: {
              family: "Montserrat, Arial, sans-serif",
              size: 12,
              weight: "bold",
            },
          },
        },
        y: {
          beginAtZero: true,
          grid: { color: guide },
          border: { color: guide },
          ticks: {
            color: ink,
            font: {
              family: "Montserrat, Arial, sans-serif",
              size: 12,
              weight: "normal",
            },
          },
          title: {
            display: true,
            text: "",
            color: ink,
            font: {
              family: "Montserrat, Arial, sans-serif",
              size: 12,
              weight: "bold",
            },
          },
        },
      },
      elements: {
        point: {
          backgroundColor: ink,
          borderWidth: 0,
          // A single observation between gaps has no line segment.
          radius: ({ chart, dataset }) => {
            const intervals = dataset.data.length - 1;
            if (intervals <= 0) return 3;
            return Math.max(1.5, Math.min(3, chart.chartArea.width / intervals / 3));
          },
        },
      },
    },
  });
}

const graphIds = ["chart1", "chart2", "chart3", "chart4"];
window.graphsAvailable = false;

if (typeof Chart === "function") {
  try {
    for (const graphId of graphIds) {
      const chart = createChart(graphId);
      if (!chart) throw new Error("Missing chart: " + graphId);
      window.charts[graphId] = chart;
    }
    window.graphsAvailable = true;
  } catch (error) {
    console.error("Graph initialization failed", error);
    // Chart.js can register an instance before its constructor throws.
    // Clean up all partial instances, without blocking the other controls.
    for (const graphId of graphIds) {
      try {
        const chart = window.charts[graphId] ?? Chart.getChart?.(graphId);
        chart?.destroy();
      } catch (cleanupError) {
        console.error("Graph initialization cleanup failed", cleanupError);
      }
    }
    window.charts = {};
  }
}

if (!window.graphsAvailable) {
  document.getElementById("graphs-status").textContent =
    "GRAPHS UNAVAILABLE — CHARTS COULD NOT BE INITIALIZED";
  document.querySelectorAll(".graph-dropdown-toggle").forEach((button) => {
    button.disabled = true;
  });
}

window.disableGraph = function (graphId) {
  const chart = window.charts[graphId];
  if (!chart) return;
  delete window.charts[graphId];
  window.onGraphDisabled?.(graphId);
  // Hide stale pixels even when Chart.js cannot release the canvas.
  document.getElementById(graphId).style.visibility = "hidden";
  document.getElementById(graphId + "-selected").disabled = true;
  document.getElementById("graphs-status").textContent =
    "ONE OR MORE GRAPHS UNAVAILABLE — RESTART TO RETRY";
  try {
    chart.destroy();
  } catch (error) {
    console.error("Graph disposal failed", error);
  }
};

window.addEventListener("resize", function () {
  for (const [graphId, chart] of Object.entries(window.charts)) {
    try {
      chart.resize();
    } catch (error) {
      console.error("Graph resize failed", error);
      window.disableGraph(graphId);
    }
  }
});

/// Search bar functionality for dashboard

const searchInput = document.querySelector(".search");

searchInput.addEventListener("input", () => {
  const query = searchInput.value.toLowerCase();
  const cards = document.querySelectorAll(".card");
  const rows = document.querySelectorAll(".info-row");

  // Filter cards in dashboard
  cards.forEach((card) => {
    const title = card.querySelector("h3").textContent.toLowerCase();
    const match = title.includes(query);
    card.style.display = match ? "flex" : "none";
  });

  // Filter PID rows in edit screen
  rows.forEach((row) => {
    const name = row.querySelector(".name").textContent.toLowerCase();
    const match = name.includes(query);
    const group = row.closest(".pid-group");
    group.style.display = match ? "block" : "none";
  });
});

/// Toggle different screens when sidebar buttons are clicked

const screens = document.querySelectorAll(".screen");
const buttons = document.querySelectorAll(".sidebar-button");

buttons.forEach((button) => {
  // Default screen is dashboard
  if (button.dataset.screen == "dashboard") {
    button.classList.add("active-button");
    button.setAttribute("aria-current", "page");
  }

  button.addEventListener("click", () => {
    const target = button.dataset.screen;

    screens.forEach((screen) => {
      screen.style.display =
        screen.id === target
          ? screen.classList.contains("grid")
            ? "flex"
            : "flex"
          : "none";
    });

    // Show different background color for clicked button
    buttons.forEach((btn) => {
      btn.classList.remove("active-button");
      btn.removeAttribute("aria-current");
    });
    button.classList.add("active-button");
    button.setAttribute("aria-current", "page");
  });
});

/// Clicking cards makes them not report data and dims them

const dashboard = document.getElementById("dashboard-cards");

dashboard.addEventListener("click", (e) => {
  const card = e.target.closest(".card");
  if (!card) return;

  if (card.classList.contains("dimmed")) {
    // undim and set to first element
    card.classList.remove("dimmed");
    dashboard.insertBefore(card, dashboard.firstChild);
  } else {
    card.classList.add("dimmed");
    dashboard.appendChild(card);
  }
});

/// Refresh serial ports

const refreshButton = document.getElementById("refresh-serial-ports");
const refreshIcon = refreshButton.querySelector("svg");

const demoModePortOption = document.createElement("li");

refreshButton.addEventListener("click", () => {
  refreshIcon.classList.add("spinning");

  emit("get-serial-ports");
});

refreshIcon.addEventListener("animationend", () => {
  refreshIcon.classList.remove("spinning");
});
