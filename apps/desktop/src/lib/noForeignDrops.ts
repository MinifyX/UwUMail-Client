// With Tauri's own drop handling off (needed for HTML5 drag & drop on Windows), a file or link
// dropped from outside lands in the webview, which would load it as the page. Drops nobody took
// are refused here; drop targets cancel the events themselves and run first (React's listeners
// sit on the root, below document). Text dropped into a field keeps working.
export const refusesDrop = (event: DragEvent): boolean => {
  if (event.defaultPrevented) return false;
  const files = event.dataTransfer?.types.includes("Files") ?? false;
  const target = event.target as HTMLElement | null;
  const editable =
    target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement || !!target?.isContentEditable;
  return files || !editable;
};

export const refuseForeignDrops = (doc: Document) => {
  const refuse = (event: DragEvent) => {
    if (!refusesDrop(event)) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "none";
  };
  doc.addEventListener("dragover", refuse);
  doc.addEventListener("drop", refuse);
};
