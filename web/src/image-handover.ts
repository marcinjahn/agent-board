/* The ways in for images: pasted, dropped or chosen. Each image is made ready for the server
   before it goes on to the prompt or to the message box. */

import { controlMessageBox } from "./components/control-view.tsx";
import { inputsNow } from "./control-view.ts";
import { pasteImages } from "./image-line.ts";
import {
  clearFinishedStatus,
  refuseImages,
  showPendingImages,
} from "./images.ts";
import { controlDraft } from "./message-box.ts";
import { drawControl } from "./page.tsx";
import * as ImageAttach from "./rules/image-attach.ts";
import type {
  Done,
  Handed,
  ImageLimits,
  ImageSource,
} from "./rules/image-attach.ts";
import { startingName } from "./server.ts";
import * as BoardStore from "./stores/board.ts";
import * as ImageStore from "./stores/images.ts";
import * as TerminalStore from "./stores/terminal.ts";
import type { OpenTerminal } from "./stores/terminal.ts";

ImageStore.intake.value = new ImageAttach.ImageIntake(prepareImage);

/* ---------- pasted, dropped and chosen ---------- */

/* Whether an image given to the terminal gets an answer: it goes into the session, or, from a
   session that has not registered yet, a refusal. Otherwise pastes and drops are the browser's. */
function answersImages(open: OpenTerminal | null): open is OpenTerminal {
  return (
    !!open &&
    (!!open.line ||
      (!!BoardStore.images.value && startingName(open.sid) !== null))
  );
}

/* `transfer` is a paste's or a drop's. */
function handedOver(transfer: DataTransfer, dropped: boolean): Handed<File> {
  return ImageAttach.handedOver(
    { text: transfer.getData("text/plain"), files: Array.from(transfer.files) },
    dropped,
  );
}

function stopEvent(event: Event): void {
  event.preventDefault();
  event.stopPropagation();
}

export function pasteIntoTerminal(event: ClipboardEvent): void {
  const open = TerminalStore.terminal.value;
  if (!answersImages(open) || !event.clipboardData) return;
  const handed = handedOver(event.clipboardData, false);
  const action = open.pasteKey
    ? open.pasteKey.pasted(handed.kind)
    : handed.kind;
  if (action !== "images" && action !== "ignore") return;
  stopEvent(event);
  if (action === "images") giveImages("terminal", handed.images);
}

export function pasteIntoMessageBox(event: ClipboardEvent): void {
  if (!answersImages(TerminalStore.terminal.value) || !event.clipboardData)
    return;
  const handed = handedOver(event.clipboardData, false);
  if (handed.kind !== "images") return;
  stopEvent(event);
  giveImages("message-box", handed.images);
}

/* What is dragged is files, never text. */
function takesDrag({ dataTransfer }: DragEvent): boolean {
  return (
    answersImages(TerminalStore.terminal.value) &&
    !!dataTransfer?.types.includes("Files")
  );
}

type MarkDrop = (marked: boolean) => void;

export function dragFilesOver(event: DragEvent, mark: MarkDrop): void {
  if (!takesDrag(event)) return;
  event.preventDefault();
  if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
  mark(!!TerminalStore.terminal.value?.line);
}

export function dragFilesAway(
  { currentTarget, relatedTarget }: DragEvent,
  mark: MarkDrop,
): void {
  const stays =
    currentTarget instanceof Node &&
    relatedTarget instanceof Node &&
    currentTarget.contains(relatedTarget);
  if (!stays) mark(false);
}

/* A drop without images is taken too, or the browser would leave the page to open the file. */
export function dropFiles(
  event: DragEvent,
  from: ImageSource,
  mark: MarkDrop,
): void {
  mark(false);
  if (!takesDrag(event) || !event.dataTransfer) return;
  stopEvent(event);
  const { images } = handedOver(event.dataTransfer, true);
  if (images.length) giveImages(from, images);
}

/* Opens the browser's file chooser, which it does only within the user's tap. */
export function chooseImages(field: HTMLInputElement): void {
  ImageStore.pickerStale.value = false;
  field.click();
}

export function takeChosenImages(field: HTMLInputElement): void {
  if (!ImageStore.pickerStale.value)
    giveImages("button", Array.from(field.files ?? []));
  field.value = "";
}

/* The one way in for images. `from` is judged now, not when the images are ready. */
function giveImages(from: ImageSource, files: File[]): void {
  const open = TerminalStore.terminal.value;
  clearFinishedStatus();
  if (open && !open.line) {
    refuseImages([ImageAttach.SENTENCES.notRegistered]);
    return;
  }
  const field = controlMessageBox()?.field;
  const destination = ImageAttach.destination({
    from,
    messageFocused: !!field && document.activeElement === field,
    messageText: controlDraft(),
    pending: ImageStore.pending.value.list().length,
  });
  ImageStore.intake.value?.give(files, (images, refusals) => {
    let refused = refusals;
    /* A session followed to its new id has a new terminal and line; as with images already in
       the line, those not yet in the prompt then wait at the message box. */
    if (
      destination === "prompt" &&
      open &&
      open === TerminalStore.terminal.value
    )
      pasteImages(open, images);
    else if (ImageStore.pending.value.add(images).length)
      refused = [...refusals, ImageAttach.SENTENCES.tooMany];
    showPendingImages();
    if (refused.length) refuseImages(refused);
  });
  drawControl({ inputs: inputsNow() });
}

/* ---------- making an image ready ---------- */

/* Calls `done(refusal)` or `done(null, image)` with the image in the form the server takes. */
function prepareImage(file: File, done: Done<File>): void {
  readyImage(file, BoardStore.images.value).then(
    (image) => {
      if (image) done(null, image);
      else done(ImageAttach.SENTENCES.tooLarge);
    },
    () => done(ImageAttach.SENTENCES.unreadable),
  );
}

/* Null for an image that stays too large. */
async function readyImage(
  file: File,
  limits: ImageLimits | null,
): Promise<File | null> {
  const data = new Uint8Array(await file.arrayBuffer());
  if (!limits) throw new Error("the board takes no images");
  let image = file;
  if (ImageAttach.sendForm(data, limits) === "smaller") {
    const smaller = await madeSmaller(file);
    /* Under the file's name, which its card shows. */
    image = new File([smaller], file.name, { type: smaller.type });
  }
  return ImageAttach.fits(image.size, limits) ? image : null;
}

async function madeSmaller(file: File): Promise<Blob> {
  const bitmap = await createImageBitmap(file);
  const { width, height } = ImageAttach.drawnSize(bitmap.width, bitmap.height);
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d");
  if (!context)
    throw new Error("the browser gives no canvas to draw the image on");
  /* A JPEG has no transparency, and without this it would turn black. */
  context.fillStyle = "#fff";
  context.fillRect(0, 0, width, height);
  context.imageSmoothingQuality = "high";
  context.drawImage(bitmap, 0, 0, width, height);
  bitmap.close();
  const blob = await new Promise<Blob | null>((resolve) =>
    canvas.toBlob(resolve, "image/jpeg", 0.9),
  );
  /* Frees the pixels now rather than at the next garbage collection. */
  canvas.width = canvas.height = 0;
  if (!blob) throw new Error("the canvas gave no JPEG");
  return blob;
}
