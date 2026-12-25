"use strict";
let known;
new EventSource("/.well-known/hearth-web/changes").onmessage = ({ data }) => {
  if (known !== undefined && known !== data) {
    location.reload();
  }
  known = data;
};
