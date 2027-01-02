"use strict";

// رمز الجلسة يصل في جزء العنوان #token=… ويبقى لهذا التبويب وحده حتى لا يضيع عند التحديث.
const hashParams = new URLSearchParams(window.location.hash.replace(/^#/, ""));
const fromLink = hashParams.get("token") || "";
if (fromLink) {
  window.sessionStorage.setItem("token", fromLink);
  window.history.replaceState(null, "", window.location.pathname);
}
const token = fromLink || window.sessionStorage.getItem("token") || "";

const byId = (id) => document.getElementById(id);
let currentId = null;
let currentView = null;
let pollTimer = null;
// لا نعيد رسم الصفحة إلا إن تغير شيء، حتى لا يضيع تحديد النص أو اختيار القسم.
let renderedView = "";
const chosenSection = new Map();
let sectionTitles = new Map();

function setStatus(text) {
  byId("status").textContent = text || "";
}

function makeEl(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function clearChildren(node) {
  while (node.firstChild) node.removeChild(node.firstChild);
}

async function api(path, options) {
  const opts = options || {};
  const headers = {};
  if (token) headers.Authorization = "Bearer " + token;
  if (opts.body !== undefined) headers["Content-Type"] = "application/json";
  const response = await fetch(path, {
    method: opts.method || "GET",
    headers: headers,
    body: opts.body !== undefined ? JSON.stringify(opts.body) : undefined,
  });
  return response;
}

async function apiJson(path, options) {
  const response = await api(path, options);
  if (!response.ok) {
    throw new Error("طلب مرفوض (الحالة " + response.status + ")");
  }
  return response.json();
}

function severityLabel(value) {
  if (value === "fatal") return "جسيم";
  if (value === "major") return "مهم";
  if (value === "minor") return "بسيط";
  return value;
}

function stateLabel(value) {
  if (value === "open") return "مفتوح";
  if (value === "resolved") return "عولج";
  if (value === "dismissed") return "تُجاوز";
  return value;
}

function approvalLabel(value) {
  if (value === "clean") return "معتمد";
  if (value === "with_open_issues") return "معتمد مع خلافات مفتوحة";
  return "بلا اعتماد بعد";
}

function sessionPath(suffix) {
  return "/api/sessions/" + encodeURIComponent(currentId) + suffix;
}

async function refreshSessions() {
  const list = await apiJson("/api/sessions");
  const box = byId("sessions");
  clearChildren(box);
  if (!Array.isArray(list) || list.length === 0) {
    box.appendChild(makeEl("li", "muted", "لا جلسات بعد."));
    return;
  }
  for (const item of list) {
    const li = makeEl("li");
    const button = makeEl("button", null, item.title || item.id);
    button.type = "button";
    button.addEventListener("click", () => {
      openSession(item.id).catch(showError);
    });
    li.appendChild(button);
    box.appendChild(li);
  }
}

function showError(error) {
  setStatus(error && error.message ? error.message : "حدث خطأ غير متوقع.");
}

async function openSession(id) {
  currentId = id;
  renderedView = "";
  byId("session-view").hidden = false;
  await refreshView();
  if (pollTimer) window.clearInterval(pollTimer);
  pollTimer = window.setInterval(() => {
    if (currentId) refreshView().catch(showError);
  }, 2000);
}

async function refreshView() {
  if (!currentId) return;
  const view = await apiJson(sessionPath(""));
  currentView = view;
  const signature = JSON.stringify(view);
  if (signature === renderedView) return;
  renderedView = signature;
  render(view);
}

function memberLabel(id) {
  if (id === "owner") return "أنت";
  if (id === "critic") return "الناقد";
  if (id === "advisor") return "المستشار";
  if (id === "ruler") return "الحَكَم";
  return id;
}

// تنسيق بسيط لما تكتبه النماذج: **غامق** وعناوين #. يُبنى بعناصر ونصوص فقط، لا HTML من النص.
function fillFormatted(element, text) {
  element.textContent = "";
  const lines = String(text).split("\n");
  lines.forEach((line, index) => {
    const heading = /^\s*#{1,6}\s+(.*)$/.exec(line);
    const parts = (heading ? heading[1] : line).split("**");
    const balanced = parts.length % 2 === 1;
    parts.forEach((part, i) => {
      const bold = heading || (balanced && i % 2 === 1);
      const node = bold ? document.createElement("strong") : document.createTextNode("");
      node.textContent = balanced || i === 0 ? part : "**" + part;
      element.appendChild(node);
    });
    if (index < lines.length - 1) element.appendChild(document.createTextNode("\n"));
  });
}

function renderIssue(issue, view) {
  const card = makeEl("div", "issue-card");
  card.dataset.state = issue.state;
  const byText = memberLabel(issue.by);
  const where = issue.section ? "قسم: " + (sectionTitles.get(issue.section) || issue.section) : "الوثيقة كلها";
  const meta = severityLabel(issue.severity) + " · " + byText + " · " + stateLabel(issue.state) + " · " + where;
  card.appendChild(makeEl("p", "issue-meta", meta));
  card.appendChild(makeEl("p", null, issue.text));
  if (issue.state === "open") {
    let sectionSelect = null;
    if (!issue.section && Array.isArray(view.sections) && view.sections.length > 0) {
      sectionSelect = makeEl("select");
      for (const section of view.sections) {
        const option = makeEl("option", null, section.title || section.id);
        option.value = section.id;
        sectionSelect.appendChild(option);
      }
      const key = currentId + "#" + issue.id;
      if (chosenSection.has(key)) sectionSelect.value = chosenSection.get(key);
      sectionSelect.addEventListener("change", () => chosenSection.set(key, sectionSelect.value));
      card.appendChild(sectionSelect);
    }
    const resolveBtn = makeEl("button", null, "عولج");
    resolveBtn.type = "button";
    resolveBtn.disabled = !!view.running;
    resolveBtn.addEventListener("click", async () => {
      try {
        const section = issue.section || (sectionSelect ? sectionSelect.value : null);
        if (!section) {
          setStatus("اختر قسمًا أولًا.");
          return;
        }
        await apiJson(sessionPath("/issues/" + issue.id + "/resolve"), {
          method: "POST",
          body: { section: section },
        });
        setStatus("");
        await refreshView();
      } catch (error) {
        showError(error);
      }
    });
    const dismissBtn = makeEl("button", null, "أتجاوزه");
    dismissBtn.type = "button";
    dismissBtn.disabled = !!view.running;
    dismissBtn.addEventListener("click", async () => {
      try {
        await apiJson(sessionPath("/issues/" + issue.id + "/dismiss"), {
          method: "POST",
          body: {},
        });
        setStatus("");
        await refreshView();
      } catch (error) {
        showError(error);
      }
    });
    card.appendChild(resolveBtn);
    card.appendChild(dismissBtn);
  }
  return card;
}

function render(view) {
  sectionTitles = new Map((view.sections || []).map((s) => [s.id, s.title]));
  const title = Array.isArray(view.messages) && view.messages.length > 0 ? view.messages[0] : view.id;
  byId("session-title").textContent = title;
  byId("running-banner").hidden = !view.running;

  let meta = "الكلفة: $" + view.cost_usd + " · ";
  meta += view.ready ? "جاهز للاعتماد" : "غير جاهز بعد";
  meta += " · " + approvalLabel(view.approval);
  if (view.error) meta += " · خطأ: " + view.error;
  byId("meta").textContent = meta;

  const questionsBox = byId("questions-box");
  const questionsList = byId("questions");
  clearChildren(questionsList);
  const questions = Array.isArray(view.questions) ? view.questions : [];
  questionsBox.hidden = questions.length === 0;
  for (const question of questions) {
    questionsList.appendChild(makeEl("li", null, question));
  }

  const messagesBox = byId("messages-box");
  const messagesList = byId("messages");
  clearChildren(messagesList);
  const messages = Array.isArray(view.messages) ? view.messages : [];
  messagesBox.hidden = messages.length <= 1;
  for (const message of messages) {
    messagesList.appendChild(makeEl("li", null, message));
  }

  const sectionsBox = byId("sections");
  clearChildren(sectionsBox);
  for (const section of view.sections || []) {
    const card = makeEl("div", "section-card");
    card.appendChild(makeEl("h4", null, section.title || section.id));
    if (section.reviewed) {
      card.appendChild(makeEl("span", "badge", "روجع"));
    }
    const body = makeEl("p", null, "");
    fillFormatted(body, section.body ? section.body : "لم يُكتب بعد.");
    card.appendChild(body);
    sectionsBox.appendChild(card);
  }

  const issuesBox = byId("issues");
  clearChildren(issuesBox);
  const issues = Array.isArray(view.issues) ? view.issues : [];
  if (issues.length === 0) {
    issuesBox.appendChild(makeEl("p", "muted", "لا اعتراضات."));
  }
  for (const issue of issues) {
    issuesBox.appendChild(renderIssue(issue, view));
  }

  const failuresBox = byId("failures-box");
  const failures = Array.isArray(view.failures) ? view.failures : [];
  // الإكمال متاح ما دامت الوثيقة غير جاهزة: الجولة المكتملة لا تكلف شيئًا، والمقطوعة تُستأنف حتى بعد إعادة التشغيل.
  failuresBox.hidden = !!view.running || (failures.length === 0 && !view.budget_exhausted && view.ready);
  let note = "الوثيقة غير جاهزة. إن كانت الجولة قد انقطعت فأكملها، ولا يتكرر دفع ثمن ما سبق.";
  if (failures.length > 0) {
    note = "تعذّر إكمال الجولة. من فشل: " + failures.map(memberLabel).join("، ");
  }
  if (view.budget_exhausted) {
    note = "بلغت الجلسة سقف الكلفة (max_cost_usd في council.toml)، فتوقف المجلس.";
  }
  const reasons = Array.isArray(view.reasons) ? view.reasons : [];
  if (reasons.length > 0) {
    note += "\nالسبب:\n" + reasons.join("\n");
  }
  byId("failures-text").textContent = note;

  const approveBtn = byId("approve-btn");
  approveBtn.disabled = !!view.running || view.approval !== "none";
  byId("download-btn").disabled = !!view.running;
  byId("say-btn").disabled = !!view.running;
}

byId("start-btn").addEventListener("click", async () => {
  try {
    const question = byId("question").value;
    if (!question.trim()) {
      setStatus("اكتب سؤالك أولًا.");
      return;
    }
    const created = await apiJson("/api/sessions", {
      method: "POST",
      body: { template: byId("template").value, question: question },
    });
    setStatus("");
    byId("question").value = "";
    await refreshSessions();
    await openSession(created.id);
  } catch (error) {
    showError(error);
  }
});

byId("say-btn").addEventListener("click", async () => {
  try {
    const text = byId("say-text").value;
    if (!text.trim()) {
      setStatus("اكتب تعقيبك أولًا.");
      return;
    }
    const response = await api(sessionPath("/say"), { method: "POST", body: { text: text } });
    if (!response.ok) {
      setStatus(response.status === 413 ? "النص طويل جدًا ولم يُرسل. اختصره." : "لم يُرسل تعقيبك (الحالة " + response.status + "). بقي في الصندوق.");
      return;
    }
    byId("say-text").value = "";
    setStatus("");
    await refreshView();
  } catch (error) {
    showError(error);
  }
});

byId("continue-btn").addEventListener("click", async () => {
  try {
    const response = await api(sessionPath("/continue"), { method: "POST", body: {} });
    setStatus(response.ok ? "" : "تعذّر الإكمال (الحالة " + response.status + ").");
    await refreshView();
  } catch (error) {
    showError(error);
  }
});

byId("approve-btn").addEventListener("click", async () => {
  try {
    if (!currentView) return;
    const response = await api(sessionPath("/approve"), {
      method: "POST",
      body: { revision: currentView.revision },
    });
    if (response.status === 409) {
      setStatus("تغيّرت الوثيقة منذ رؤيتك لها. راجعها ثم اعتمد من جديد.");
    } else if (!response.ok) {
      setStatus("تعذّر الاعتماد (الحالة " + response.status + ").");
    } else {
      setStatus("");
    }
    await refreshView();
  } catch (error) {
    showError(error);
  }
});

byId("download-btn").addEventListener("click", async () => {
  try {
    const response = await api(sessionPath("/export"));
    if (!response.ok) {
      setStatus("تعذّر التنزيل (الحالة " + response.status + ").");
      return;
    }
    const text = await response.text();
    const blob = new Blob([text], { type: "text/markdown; charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const link = makeEl("a");
    link.href = url;
    link.download = "council.md";
    document.body.appendChild(link);
    link.click();
    link.remove();
    URL.revokeObjectURL(url);
  } catch (error) {
    showError(error);
  }
});

if (!token) {
  byId("token-warning").hidden = false;
}
refreshSessions().catch(showError);
