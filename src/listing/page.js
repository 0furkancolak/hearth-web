"use strict";
const body = document.querySelector("tbody");
const parent = body.querySelector(".parent");
const rows = [...body.rows].filter((row) => row !== parent);
const nameOf = (row) => row.querySelector("a").textContent;

for (const time of document.querySelectorAll("time")) {
  time.textContent = new Date(time.dataset.seconds * 1000).toLocaleString();
}

const search = document.querySelector("input");
search.hidden = false;
const filter = () => {
  const wanted = search.value.toLocaleLowerCase();
  for (const row of rows) {
    row.hidden = !nameOf(row).toLocaleLowerCase().includes(wanted);
  }
};
search.addEventListener("input", filter);
// Browsers restore the text when the visitor comes back to the page.
filter();

const comparisons = {
  name: (a, b) => nameOf(a).localeCompare(nameOf(b), undefined, { numeric: true }),
  size: (a, b) => a.dataset.size - b.dataset.size,
  time: (a, b) => a.dataset.time - b.dataset.time,
};
const headings = document.querySelectorAll("th[data-key]");
for (const heading of headings) {
  const button = document.createElement("button");
  button.textContent = heading.textContent;
  heading.replaceChildren(button);
  button.addEventListener("click", () => {
    const direction = heading.ariaSort === "ascending" ? -1 : 1;
    headings.forEach((other) => { other.ariaSort = null; });
    heading.ariaSort = direction === 1 ? "ascending" : "descending";
    const compare = comparisons[heading.dataset.key];
    const isDirectory = (row) => "directory" in row.dataset;
    rows.sort((a, b) => isDirectory(b) - isDirectory(a) || direction * compare(a, b));
    body.append(...rows);
  });
}
