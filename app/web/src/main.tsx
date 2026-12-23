import "@fontsource-variable/inter";
import "@fontsource-variable/source-serif-4";
import "./style.css";
import { StrictMode, lazy, Suspense } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter, Link, NavLink, Route, Routes, useLocation } from "react-router";
import { useApi, day, type Overview } from "./api";
import { Chains } from "./pages/Chains";
import { Evidence } from "./pages/Evidence";
import { Market } from "./pages/Market";
import { Practice } from "./pages/Practice";

// The map library is large, so it loads on its own.
const MapPage = lazy(() => import("./pages/Map"));

function App() {
  const onMap = useLocation().pathname === "/";
  const { data } = useApi<Overview>("/overview");
  return (
    <div className={onMap ? "app fixed" : "app"}>
      <header className="top">
        <Link to="/">RadarTrader</Link>
        <nav aria-label="Pages">
          <NavLink to="/" end>Map</NavLink>
          <NavLink to="/chains">Chains</NavLink>
          <NavLink to="/evidence">Evidence</NavLink>
          <NavLink to="/market">Market test</NavLink>
          <NavLink to="/practice">Practice trades</NavLink>
        </nav>
      </header>
      {onMap ? (
        <Suspense fallback={<div className="loading">Loading the map…</div>}>
          <MapPage />
        </Suspense>
      ) : (
        <main className="page">
          <Routes>
            <Route path="/chains" element={<Chains />} />
            <Route path="/evidence" element={<Evidence />} />
            <Route path="/market" element={<Market />} />
            <Route path="/practice" element={<Practice />} />
            <Route path="*" element={<h1>There is no page here</h1>} />
          </Routes>
          <footer className="credits">
            {data && `${data.readings.toLocaleString()} radar readings of ${data.stores} stores in ${data.areas} of ${data.areas_total} areas, up to ${day(data.last_pass)}. `}
            Contains modified Copernicus Sentinel data 2018–2026. Lots and maps © OpenStreetMap contributors. Not investment advice.
          </footer>
        </main>
      )}
    </div>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <BrowserRouter>
      <App />
    </BrowserRouter>
  </StrictMode>,
);
