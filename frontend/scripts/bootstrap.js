const { listen, emit } = window.__TAURI__.event;

window.charts = {};

function createChart(graphId) {
  const chart = document.getElementById(graphId);
  if (!chart || typeof Chart !== "function") return;

  const ctx = chart.getContext("2d");
  if (!ctx) return;

  return new Chart(ctx, {
    type: "line",
    data: {
      labels: [],
      datasets: [
        {
          data: [],
          borderColor: "#f7f3ff",
          borderWidth: 2,
          fill: false,
          tension: 0.1,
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
          ticks: {
            color: "#f7f3ff",
            font: {
              family: "Montserrat, Arial, sans-serif",
              size: 12,
              weight: "normal",
            },
          },
          title: {
            display: true,
            text: "",
            color: "#f7f3ff",
            font: {
              family: "Montserrat, Arial, sans-serif",
              size: 12,
              weight: "bold",
            },
          },
        },
        y: {
          beginAtZero: true,
          ticks: {
            color: "#f7f3ff",
            font: {
              family: "Montserrat, Arial, sans-serif",
              size: 12,
              weight: "normal",
            },
          },
          title: {
            display: true,
            text: "",
            color: "#f7f3ff",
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
          radius: 0,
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
  const canvas = document.getElementById(graphId);
  const toggle = document.getElementById(graphId + "-selected");
  if (canvas) canvas.style.visibility = "hidden";
  if (toggle) {
    toggle.disabled = true;
    toggle.dataset.value = "0";
    toggle.textContent = "UNAVAILABLE";
  }
  const menu = document.getElementById(graphId + "-menu");
  if (menu) menu.style.display = "none";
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

/// Toggle different screens when sidebar buttons are clicked

const screens = document.querySelectorAll(".screen");
const buttons = document.querySelectorAll(".sidebar-button");

buttons.forEach((button) => {
  // Default screen is dashboard
  if (button.dataset.screen == "dashboard") {
    button.classList.add("active-button");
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
    buttons.forEach((btn) => btn.classList.remove("active-button"));
    button.classList.add("active-button");
  });
});

/// Dimming changes the reading's prominence. Only the pause control stops updates.

const dashboard = document.getElementById("dashboard-cards");

function toggleCard(event) {
  const card = event.target.closest(".card");
  if (!card || card.parentElement !== dashboard) return;
  const focused = document.activeElement === card;
  const dimmed = card.classList.toggle("dimmed");
  card.ariaPressed = String(dimmed);
  if (dimmed) dashboard.appendChild(card);
  else dashboard.prepend(card);
  if (focused) card.focus();
}

dashboard.addEventListener("click", toggleCard);
dashboard.addEventListener("keydown", event => {
  if (event.key !== "Enter" && event.key !== " ") return;
  event.preventDefault();
  if (!event.repeat) toggleCard(event);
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
