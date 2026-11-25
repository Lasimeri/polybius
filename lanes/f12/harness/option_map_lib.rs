// Obsolete. This file was a rustc build harness for zc-option-map while the crate could not be
// built through cargo (lane f04's zc-schema did not compile yet). Cargo builds the crate now
// (`ZC_LANE=f12 ./x test -p zc-option-map`), so nothing includes this file any more. Lane files
// cannot be deleted by a lane agent; the coordinator may remove lanes/f12/harness/.
