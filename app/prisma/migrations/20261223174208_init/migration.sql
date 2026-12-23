-- CreateTable
CREATE TABLE "store" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "chain" TEXT NOT NULL,
    "area" TEXT NOT NULL,
    "lat" REAL NOT NULL,
    "lon" REAL NOT NULL,
    "lotM2" INTEGER NOT NULL,
    "lot" TEXT NOT NULL,
    "roof" TEXT NOT NULL,
    "excluded" BOOLEAN NOT NULL,
    "monthly" TEXT NOT NULL,
    "holidays" TEXT NOT NULL
);

-- CreateTable
CREATE TABLE "chain_quarter" (
    "chain" TEXT NOT NULL,
    "quarter" INTEGER NOT NULL,
    "lot" REAL NOT NULL,
    "lotSe" REAL NOT NULL,
    "roof" REAL,
    "roofSe" REAL,
    "areas" INTEGER NOT NULL,

    PRIMARY KEY ("chain", "quarter")
);

-- CreateTable
CREATE TABLE "snapshot" (
    "id" INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    "builtAt" DATETIME NOT NULL,
    "readings" INTEGER NOT NULL,
    "areas" INTEGER NOT NULL,
    "areasTotal" INTEGER NOT NULL,
    "stores" INTEGER NOT NULL,
    "leftOut" INTEGER NOT NULL,
    "lastPass" TEXT NOT NULL,
    "gates" TEXT NOT NULL,
    "evidence" TEXT NOT NULL
);

-- CreateTable
CREATE TABLE "lot" (
    "id" INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    "name" TEXT NOT NULL,
    "lat" REAL NOT NULL,
    "lon" REAL NOT NULL,
    "lotM2" INTEGER NOT NULL,
    "outline" TEXT NOT NULL,
    "roof" TEXT,
    "status" TEXT NOT NULL DEFAULT 'queued',
    "progress" INTEGER NOT NULL DEFAULT 0,
    "total" INTEGER NOT NULL DEFAULT 0,
    "error" TEXT,
    "createdAt" DATETIME NOT NULL,
    "refreshedAt" DATETIME
);

-- CreateTable
CREATE TABLE "lot_reading" (
    "lotId" INTEGER NOT NULL,
    "sceneId" TEXT NOT NULL,
    "takenAt" DATETIME NOT NULL,
    "orbit" INTEGER NOT NULL,
    "lotDb" REAL NOT NULL,
    "roofDb" REAL,

    PRIMARY KEY ("lotId", "sceneId"),
    CONSTRAINT "lot_reading_lotId_fkey" FOREIGN KEY ("lotId") REFERENCES "lot" ("id") ON DELETE CASCADE ON UPDATE CASCADE
);

-- CreateTable
CREATE TABLE "practice_order" (
    "id" INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT,
    "key" TEXT NOT NULL,
    "chain" TEXT NOT NULL,
    "ticker" TEXT NOT NULL,
    "quarter" INTEGER NOT NULL,
    "rule" TEXT NOT NULL,
    "side" TEXT NOT NULL,
    "amount" REAL NOT NULL,
    "overridden" BOOLEAN NOT NULL,
    "price" REAL NOT NULL,
    "placedAt" DATETIME NOT NULL,
    "closePrice" REAL,
    "closedAt" DATETIME
);

-- CreateTable
CREATE TABLE "forecast" (
    "chain" TEXT NOT NULL,
    "month" INTEGER NOT NULL,
    "points" REAL NOT NULL,
    "low" REAL NOT NULL,
    "high" REAL NOT NULL,
    "market" REAL,
    "madeAt" DATETIME NOT NULL,
    "digest" TEXT NOT NULL,
    "result" REAL,

    PRIMARY KEY ("chain", "month")
);

-- CreateIndex
CREATE INDEX "store_chain_area_idx" ON "store"("chain", "area");

-- CreateIndex
CREATE UNIQUE INDEX "practice_order_key_key" ON "practice_order"("key");
