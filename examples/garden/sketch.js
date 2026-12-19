const response = await fetch(new URL("assets/lantern.json", import.meta.url));
const description = document.querySelector("[data-description]");

if (response.ok) {
  const captions = await response.json();
  const bridge = document.querySelector("[data-bridge]");
  const button = document.querySelector("button");
  button.addEventListener("click", () => {
    const lit = button.getAttribute("aria-pressed") === "false";
    button.setAttribute("aria-pressed", String(lit));
    bridge.classList.toggle("lit", lit);
    description.textContent = lit ? captions.lit : captions.dark;
  });
  button.hidden = false;
}
