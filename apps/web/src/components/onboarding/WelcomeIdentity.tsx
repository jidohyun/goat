import { PRODUCT_NAME } from "../../brand/product";

export function WelcomeIdentity() {
  return (
    <div className="flex items-center gap-2" role="img" aria-label={PRODUCT_NAME}>
      <span className="text-2xl font-medium tracking-tight">{PRODUCT_NAME}</span>
    </div>
  );
}
