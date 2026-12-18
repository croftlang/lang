/* Runs Logistics for the test target, then finds the sample cargo, so the
   test can check the journey played out as scripted. The program never
   finds a handling event, so its C has no HandlingEvents find to call. */
#include <stdio.h>
#include "program.h"

int croft_program_main(int argc, char **argv);

int main(int argc, char **argv)
{
    int status = croft_program_main(argc, argv);
    croft_result_Shipping_Cargo_error cargo;
    Shipping_Delivery *delivery = &cargo.value.delivery;
    Shipping_Cargos_find(1, &cargo);
    printf("status %d\n", status);
    printf("legs %u\n", (unsigned) cargo.value.itinerary.legs.length);
    printf("claimed %d at %.*s\n",
           delivery->transport_status == Shipping_TransportStatus_Claimed,
           (int) delivery->last_location.value.value.length,
           delivery->last_location.value.value.text);
    printf("misdirected %d\n", (int) delivery->misdirected);
    return 0;
}
