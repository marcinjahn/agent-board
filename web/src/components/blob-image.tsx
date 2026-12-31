/* An image of something the page holds or has to ask for with its token, which the address of an
   image could not carry. */

import type { ImgHTMLAttributes } from "preact";
import { useEffect, useState } from "preact/hooks";

/* `of` names what `read` gives: another one is read anew. Nothing stands until it is read. */
export function BlobImage({
  of,
  read,
  ...attributes
}: Omit<ImgHTMLAttributes, "src"> & {
  of: string;
  read: () => Promise<Blob>;
}) {
  const [shown, setShown] = useState<{ of: string; address: string } | null>(
    null,
  );
  useEffect(() => {
    let address: string | null = null;
    let gone = false;
    read().then(
      (blob) => {
        if (gone) return;
        address = URL.createObjectURL(blob);
        setShown({ of, address });
      },
      () => {},
    );
    return () => {
      gone = true;
      if (address !== null) URL.revokeObjectURL(address);
    };
  }, [of]);
  return shown?.of === of ? <img {...attributes} src={shown.address} /> : null;
}
