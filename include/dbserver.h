#pragma once
#include "model.h"

// Backup and restore. The library contains these functions only with the Cargo feature "backup".
// All text is UTF-16 and stays valid until return. Paths are absolute.
namespace LimeStore
{
struct Restore;

enum class Part { Database, Table, Settings, Safety, Package };
enum class Status
{
    Done,
    Failed,
    Kept,      // A table of the user is not in the package. It stays.
    Ignored,   // The package has a file that this version does not know.
    Supplied,  // The installer supplies this table. The backup does not contain it.
    Absent     // The computer has no database. A safety backup is not possible.
};
enum class Code
{
    Ok, Busy, NoDatabase, Io, DiskFull, NotBackup, Damaged, Newer, Unsafe, TooLarge,
    OtherSchema, DatabaseBusy, Sqlite, LivePath, Upgrade, Internal = 100
};

// A settings file or a table of the user. The role identifies it on each platform.
struct ProfileFile { Part part; Text role, name, path; };
struct Profile
{
    Text database, legacy;  // The database, and its former name for a profile without the rename.
    Text seed;              // The supplied database for the first use and for an upgrade.
    Text safety;            // The automatic backup before a restore. Each restore replaces it.
    Text installed;         // The folder with the supplied tables.
    Text product, version;
    const ProfileFile* files; size_t fileCount;
    const Text* supplied; size_t suppliedCount;  // SHA-256 values of earlier supplied tables.
};

// The callback must not throw. The name is the path in the package or the path of a backup.
// After an error, the callback gets Part::Package, Status::Failed, and a technical detail.
typedef void (*Report)(void* context, Part part, Status status, Text name, Text detail);

extern "C" {
Code lime_backup_create(const Profile*, Text output, Report, void* context);
// Check a package and list its content. The live data does not change. Returns null after an error.
Restore* lime_restore_open(const Profile*, Text input, Report, void* context, Code* code);
// Write a safety backup and restore. After an error, the live database has its old data. If the
// result is Code::Ok, the report contains the result for each table and each settings file.
Code lime_restore_apply(Restore*, Report, void* context);
void lime_restore_close(Restore*);
}
}
