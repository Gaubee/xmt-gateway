import { Field, FieldLabel } from "@ui-sdk/react/field"
import { Input } from "@ui-sdk/react/input"
import {
  PasswordInput,
  PasswordInputControl,
  PasswordInputToggle,
} from "@ui-sdk/react/password-input"
import { EyeIcon, EyeOffIcon } from "lucide-react"
import type { ReactNode } from "react"

export function TextField({
  label,
  value,
  onValueChange,
  placeholder,
  type = "text",
  autoComplete,
}: {
  label: string
  value: string
  onValueChange: (v: string) => void
  placeholder?: string
  type?: string
  autoComplete?: string
}) {
  return (
    <Field className="s-field">
      <FieldLabel className="s-field-label">{label}</FieldLabel>
      <Input
        className="s-input"
        type={type}
        placeholder={placeholder}
        autoComplete={autoComplete}
        value={value}
        onValueChange={onValueChange}
      />
    </Field>
  )
}

export function PasswordField({
  label,
  value,
  onValueChange,
  placeholder,
}: {
  label: string
  value: string
  onValueChange: (v: string) => void
  placeholder?: string
}) {
  return (
    <Field className="s-field">
      <FieldLabel className="s-field-label">{label}</FieldLabel>
      <PasswordInput className="s-password" value={value} onValueChange={onValueChange}>
        <PasswordInputControl className="s-input" placeholder={placeholder} />
        <PasswordInputToggle className="s-password-toggle" aria-label="显示或隐藏密码">
          {(state: { visible: boolean }) =>
            state.visible ? <EyeOffIcon aria-hidden="true" /> : <EyeIcon aria-hidden="true" />
          }
        </PasswordInputToggle>
      </PasswordInput>
    </Field>
  )
}

export function Notice({ tone, children }: { tone: "err" | "ok"; children: ReactNode }) {
  return (
    <div className="s-notice" data-tone={tone} role={tone === "err" ? "alert" : "status"}>
      {children}
    </div>
  )
}
