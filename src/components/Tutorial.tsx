import { ArrowLeft, ArrowRight } from "@phosphor-icons/react";
import { useEffect, useState } from "react";
import add from "../assets/tutorial/add.webp";
import advanced from "../assets/tutorial/advanced.webp";
import done from "../assets/tutorial/done.webp";
import setup from "../assets/tutorial/setup.webp";
import share from "../assets/tutorial/share.webp";

const STEPS = [
  {
    image: add,
    title: "Welcome to ByteTrim",
    text: "Shrink video, audio, images and PDFs, and remove hidden data like GPS location. Drop files or folders anywhere. Your originals are never changed.",
  },
  {
    image: done,
    title: "Pick a size, press Trim",
    text: "Choose a preset or type your own limit. Strip only removes metadata without recompressing anything.",
  },
  {
    image: advanced,
    title: "Fine control when you want it",
    text: "Advanced holds codec, resolution, frame rate, audio and image options. PDF settings appear when you add a PDF.",
  },
  {
    image: share,
    title: "Send it with a link",
    text: "Share creates a Cloudflare link to your trimmed files that works while ByteTrim is open.",
  },
  {
    image: setup,
    title: "First launch: FFmpeg and cloudflared",
    text: "ByteTrim downloads them once, only if this computer lacks them: FFmpeg (about 115 MB) handles video and audio, cloudflared (about 55 MB) makes share links. Both are checksum-verified.",
  },
  {
    image: add,
    title: "Ready when you are",
    text: "A shortcut is added to your desktop, and new versions from GitHub are verified and installed automatically.",
  },
];

export function Tutorial({ onClose }: { onClose: () => void }) {
  const [step, setStep] = useState(0);
  const { image, title, text } = STEPS[step];
  const last = step === STEPS.length - 1;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
      if (e.key === "ArrowRight") setStep((s) => Math.min(s + 1, STEPS.length - 1));
      if (e.key === "ArrowLeft") setStep((s) => Math.max(s - 1, 0));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="fixed inset-0 z-20 flex animate-fade items-center justify-center bg-black/55">
      <div role="dialog" aria-modal="true" aria-label="Getting started" className="w-[520px] animate-pop overflow-hidden rounded-xl border border-line bg-card shadow-lg">
        <div className="flex h-64 items-center justify-center border-b border-line bg-canvas p-3">
          <img key={step} src={image} alt="" className="max-h-full animate-rise rounded-md border border-line" />
        </div>
        <div key={title} className="h-28 animate-fade px-5 pt-4">
          <h2 className="mb-1 font-display text-lg font-semibold tracking-tight">{title}</h2>
          <p className="text-muted">{text}</p>
        </div>
        <div className="flex items-center gap-2 px-5 pb-4">
          <div className="mr-auto flex gap-1.5">
            {STEPS.map((s, i) => (
              <button
                key={s.title}
                aria-label={`Step ${i + 1}`}
                onClick={() => setStep(i)}
                className={`h-1.5 rounded-full transition-all ${i === step ? "w-5 bg-ink" : "w-1.5 bg-line"}`}
              />
            ))}
          </div>
          {step === 0 ? (
            <button className="btn" onClick={onClose}>
              Skip
            </button>
          ) : (
            <button className="btn" onClick={() => setStep(step - 1)}>
              <ArrowLeft size={14} /> Back
            </button>
          )}
          <button className="btn btn-primary w-28" onClick={() => (last ? onClose() : setStep(step + 1))}>
            {last ? "Get started" : "Next"}
            {!last && <ArrowRight size={14} weight="bold" />}
          </button>
        </div>
      </div>
    </div>
  );
}
