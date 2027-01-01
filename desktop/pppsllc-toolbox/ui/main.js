const { invoke } = window.__TAURI__.core;
const { getVersion } = window.__TAURI__.app;
const { listen } = window.__TAURI__.event;
const toolList = document.querySelector("#tools");
const toolTemplate = document.querySelector("#tool");
const problem = document.querySelector("#problem");
const refreshButton = document.querySelector("#refresh");
const toolboxUpdate = document.querySelector("#toolbox-update");
const RECHECK_AFTER_MS = 10 * 60 * 1000;
const tools = [];

/** An update is offered until the user picks an older version to stay on. */
function wantsLatest(tool) {
  return tool.latest !== null && !tool.installed.includes(tool.latest) && !tool.keepsOlder;
}

function describe(tool) {
  if (tool.status) return tool.status;
  if (tool.error) return tool.error;
  if (tool.selected === null) return tool.latest ? `Version ${tool.latest} available` : "Not released yet";
  return wantsLatest(tool) ? `Version ${tool.latest} available (you have ${tool.selected})` : `Version ${tool.selected} installed`;
}

function showVersions(tool) {
  const list = tool.el.versions;
  list.replaceChildren();
  const versions = new Set([...tool.available, ...tool.installed]);
  if (versions.size === 0) {
    const empty = document.createElement("li");
    empty.className = "empty";
    empty.textContent = "No versions yet.";
    list.append(empty);
    return;
  }
  for (const version of versions) {
    const installed = tool.installed.includes(version);
    const row = document.createElement("li");
    row.classList.toggle("selected", version === tool.selected);

    const pick = document.createElement("button");
    pick.className = "pick";
    pick.textContent = version;
    pick.disabled = tool.busy;
    pick.title = installed ? `Use ${version}` : `Install ${version}`;
    pick.addEventListener("click", () => pickVersion(tool, version));
    if (!installed) {
      const note = document.createElement("span");
      note.className = "note";
      note.textContent = "Install";
      pick.append(note);
    }
    row.append(pick);

    if (installed) {
      const remove = document.createElement("button");
      remove.className = "remove";
      remove.textContent = "Remove";
      remove.title = `Remove ${version}`;
      remove.setAttribute("aria-label", `Remove ${version}`);
      remove.disabled = tool.busy;
      remove.addEventListener("click", () => removeVersion(tool, version));
      row.append(remove);
    }
    list.append(row);
  }
}

function showProjects(tool) {
  const list = tool.el.projects;
  const hint = document.createElement("li");
  hint.className = "empty";
  hint.textContent = tool.projects.length ? "Opens in the version that last saved the project." : "No projects yet.";
  list.replaceChildren(hint);
  for (const project of tool.projects) {
    const row = document.createElement("li");
    const open = document.createElement("button");
    open.textContent = project.name;
    open.title = project.path;
    open.disabled = tool.busy || project.version === null;
    open.addEventListener("click", () => openProject(tool, project));
    const note = document.createElement("span");
    note.className = "note";
    note.textContent = project.version ?? "Version not recorded";
    open.append(note);
    row.append(open);
    list.append(row);
  }
}

function showTool(tool) {
  if (!tool.installed.includes(tool.selected)) tool.selected = tool.installed[0] ?? null;
  const installs = tool.selected === null || wantsLatest(tool);
  const { action, status, progress, bar, toggle } = tool.el;

  action.textContent = !installs ? "Open" : tool.installed.length ? "Update" : "Install";
  action.classList.toggle("install", installs);
  action.disabled = tool.busy || (installs && tool.latest === null);
  status.textContent = describe(tool);
  status.classList.toggle("error", Boolean(tool.error) && !tool.status);
  toggle.disabled = false;

  progress.hidden = tool.percent === null;
  progress.classList.toggle("unpacking", tool.percent !== null && tool.percent >= 100);
  bar.style.width = `${Math.min(tool.percent ?? 0, 100)}%`;
  showVersions(tool);
  showProjects(tool);
  refreshButton.disabled = tools.some((each) => each.busy);
}

async function refresh(tool) {
  tool.busy = true;
  tool.status = tool.installed.length ? "" : "Checking for versions...";
  tool.error = "";
  showTool(tool);
  try {
    tool.available = await invoke("available_versions", { toolId: tool.id });
    tool.latest = tool.available[0] ?? null;
  } catch (error) {
    if (tool.installed.length === 0) tool.error = `${error}`;
  }
  tool.checkedAt = Date.now();
  tool.status = "";
  tool.busy = false;
  showTool(tool);
}

async function install(tool, version) {
  tool.busy = true;
  tool.status = `Installing ${version}...`;
  tool.error = "";
  tool.percent = 0;
  showTool(tool);
  try {
    await invoke("install", { toolId: tool.id, version });
    if (!tool.installed.includes(version)) tool.installed.push(version);
    tool.selected = version;
    tool.keepsOlder = version !== tool.latest;
  } catch (error) {
    tool.error = `Could not install ${version}. ${error}`;
  }
  tool.status = "";
  tool.percent = null;
  tool.busy = false;
  showTool(tool);
}

async function start(tool) {
  tool.busy = true;
  tool.status = `Opening ${tool.name}...`;
  tool.error = "";
  showTool(tool);
  try {
    await invoke("start", { toolId: tool.id, version: tool.selected });
  } catch (error) {
    tool.error = `Could not open ${tool.name} ${tool.selected}. ${error}`;
  }
  tool.status = "";
  tool.busy = false;
  showTool(tool);
}

async function openProject(tool, project) {
  tool.busy = true;
  tool.status = `Opening ${project.name} in ${project.version}...`;
  tool.error = "";
  showTool(tool);
  try {
    await invoke("open_project", { toolId: tool.id, path: project.path });
  } catch (error) {
    tool.error = `Could not open ${project.name} in ${project.version}. ${error}`;
  }
  tool.status = "";
  tool.percent = null;
  tool.busy = false;
  showTool(tool);
}

async function toggleProjects(tool) {
  const { projects, projectsToggle } = tool.el;
  const open = projects.hidden;
  if (open) {
    try {
      tool.projects = await invoke("list_projects", { toolId: tool.id });
      tool.error = "";
    } catch (error) {
      tool.error = `Could not list the projects. ${error}`;
    }
    showTool(tool);
  }
  projects.hidden = !open;
  projectsToggle.setAttribute("aria-expanded", String(open));
}

function pickVersion(tool, version) {
  if (!tool.installed.includes(version)) return install(tool, version);
  tool.selected = version;
  tool.keepsOlder = version !== tool.latest;
  tool.error = "";
  showTool(tool);
}

async function removeVersion(tool, version) {
  tool.busy = true;
  tool.error = "";
  showTool(tool);
  try {
    await invoke("remove", { toolId: tool.id, version });
    tool.installed = tool.installed.filter((installed) => installed !== version);
  } catch (error) {
    tool.error = `Could not remove ${version}. ${error}`;
  }
  tool.busy = false;
  showTool(tool);
}

/** One panel per tool. */
function addTool(tool) {
  const panel = toolTemplate.content.firstElementChild.cloneNode(true);
  const find = (selector) => panel.querySelector(selector);
  find(".icon").src = `icons/${tool.id}.png`;
  find(".name").textContent = tool.name;
  find(".namesake").textContent = `after ${tool.namesake}`;
  find(".description").textContent = tool.description;
  tool.el = {
    action: find(".action"),
    status: find(".status"),
    progress: find(".progress"),
    bar: find(".bar"),
    toggle: find(".versions-toggle"),
    versions: find(".versions"),
    projectsToggle: find(".projects-toggle"),
    projects: find(".projects"),
  };
  tool.el.projectsToggle.hidden = !tool.hasProjects;
  tool.el.projectsToggle.addEventListener("click", () => toggleProjects(tool));
  tool.el.action.addEventListener("click", () => {
    if (tool.selected === null || wantsLatest(tool)) install(tool, tool.latest);
    else start(tool);
  });
  tool.el.toggle.addEventListener("click", () => {
    const open = tool.el.versions.hidden;
    tool.el.versions.hidden = !open;
    tool.el.toggle.setAttribute("aria-expanded", String(open));
  });
  toolList.append(panel);
}

async function showTools() {
  document.querySelector("#toolbox-version").textContent = `PPPSLLC Toolbox ${await getVersion()}`;
  const listed = await invoke("list_tools");
  for (const tool of listed) {
    Object.assign(tool, {
      latest: null,
      available: [],
      projects: [],
      selected: tool.current,
      keepsOlder: false,
      busy: false,
      status: "",
      error: "",
      percent: null,
      checkedAt: 0,
    });
    tools.push(tool);
    addTool(tool);
    showTool(tool);
    refresh(tool);
  }
}

listen("install-progress", ({ payload }) => {
  const tool = tools.find((tool) => tool.id === payload.toolId);
  tool.percent = payload.percent;
  tool.status = payload.percent < 100 ? `Downloading ${payload.version}... ${payload.percent}%` : `Unpacking ${payload.version}...`;
  showTool(tool);
});

refreshButton.addEventListener("click", () => {
  for (const tool of tools) if (!tool.busy) refresh(tool);
});
window.addEventListener("focus", () => {
  for (const tool of tools) {
    if (!tool.busy && Date.now() - tool.checkedAt > RECHECK_AFTER_MS) refresh(tool);
  }
});

toolboxUpdate.addEventListener("click", async () => {
  toolboxUpdate.disabled = true;
  toolboxUpdate.textContent = "Updating...";
  try {
    await invoke("install_toolbox_update");
  } catch (error) {
    toolboxUpdate.disabled = false;
    toolboxUpdate.textContent = `Update failed: try again (${error})`;
  }
});

showTools().catch((error) => {
  problem.hidden = false;
  problem.textContent = `Could not read the installed tools. ${error}`;
});
invoke("check_toolbox_update")
  .then((version) => {
    toolboxUpdate.hidden = version === null;
  })
  .catch(() => {});
