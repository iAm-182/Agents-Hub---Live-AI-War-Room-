import React from "react";

interface AgentAvatarProps {
  name: string;
  image?: string | null;
  color?: string;
  sizeClass?: string;
  textClass?: string;
  roundedClass?: string;
  className?: string;
}

export function getInitials(name: string): string {
  const parts = name
    .trim()
    .split(/\s+/)
    .filter(Boolean);
  if (parts.length === 0) return "?";
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
  return `${parts[0][0]}${parts[1][0]}`.toUpperCase();
}

export const AgentAvatar: React.FC<AgentAvatarProps> = ({
  name,
  image,
  color = "#22d3ee",
  sizeClass = "w-9 h-9",
  textClass = "text-xs",
  roundedClass = "rounded-full",
  className = "",
}) => {
  if (image && image.trim().length > 0) {
    return (
      <img
        src={image}
        alt={name}
        className={`${sizeClass} ${roundedClass} object-cover object-top shrink-0 select-none ${className}`}
      />
    );
  }

  return (
    <div
      className={`${sizeClass} ${roundedClass} ${textClass} font-black tracking-tight flex items-center justify-center shrink-0 select-none ${className}`}
      style={{
        backgroundColor: `${color}22`,
        color: "#f8fafc",
      }}
    >
      {getInitials(name)}
    </div>
  );
};

export function readImageFileAsDataUrl(file: File, maxSize = 256): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(new Error("Gagal membaca file gambar"));
    reader.onload = () => {
      const src = String(reader.result || "");
      const img = new Image();
      img.onerror = () => resolve(src);
      img.onload = () => {
        const scale = Math.min(1, maxSize / Math.max(img.width, img.height));
        const w = Math.max(1, Math.round(img.width * scale));
        const h = Math.max(1, Math.round(img.height * scale));
        const canvas = document.createElement("canvas");
        canvas.width = w;
        canvas.height = h;
        const ctx = canvas.getContext("2d");
        if (!ctx) {
          resolve(src);
          return;
        }
        ctx.drawImage(img, 0, 0, w, h);
        const webp = canvas.toDataURL("image/webp", 0.88);
        if (webp.startsWith("data:image/webp")) {
          resolve(webp);
        } else {
          resolve(canvas.toDataURL("image/png"));
        }
      };
      img.src = src;
    };
    reader.readAsDataURL(file);
  });
}
